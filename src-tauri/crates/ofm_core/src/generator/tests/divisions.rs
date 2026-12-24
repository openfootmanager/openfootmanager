//! A package's clubs play at the standard of the division its leagues put them in (#1524), through
//! the builder a career uses.

use super::*;

/// The strongest and the weakest club of England's lower half, and an authored player there.
const LOWER_STRONGEST: &str = "eng-4";
const LOWER_WEAKEST: &str = "eng-7";
const AUTHORED: &str = "authored-0";

/// Eight English clubs, 900 down to 550, and eight Portuguese, 740 down to 390, whose reputations
/// are pinned. England plays in `english_leagues` divisions of equal size, Portugal in one.
fn package_with(english_leagues: usize) -> package::WorldPackage {
    let club = |country: &str, index: usize, reputation: usize| -> TeamDef {
        serde_json::from_value(serde_json::json!({
            "id": format!("{}-{index}", country.to_lowercase()),
            "name": format!("{country} {index}"), "city": "City", "country": country,
            "reputationRange": [reputation, reputation],
            "colors": { "primary": "#000000", "secondary": "#ffffff" },
        }))
        .expect("the club deserializes")
    };
    let league = |country: &str, level: usize, clubs: std::ops::Range<usize>| {
        serde_json::json!({
            "id": format!("{country}-{level}"), "name": "League", "type": "League",
            "scope": "Domestic", "countryId": country, "priority": level + 1,
            "format": { "kind": "LeagueTable" },
            "participants": { "explicit": clubs
                .map(|index| format!("{}-{index}", country.to_lowercase()))
                .collect::<Vec<_>>() },
        })
    };
    let size = 8 / english_leagues;
    let mut leagues: Vec<serde_json::Value> = (0..english_leagues)
        .map(|level| league("ENG", level, level * size..(level + 1) * size))
        .collect();
    leagues.push(league("PT", 0, 0..8));
    let mut written = authored_player(0, Position::Forward);
    written.club = LOWER_STRONGEST.to_string();
    let mut package = package::WorldPackage::default();
    package.teams = (0..8)
        .map(|index| club("ENG", index, 900 - 50 * index))
        .chain((0..8).map(|index| club("PT", index, 740 - 50 * index)))
        .collect();
    package.players = vec![written];
    package.competitions = serde_json::from_value(leagues.into()).expect("the leagues deserialize");
    package
}

/// The players of the world a career builds from `package`, always from the same seed.
fn players_of(package: &package::WorldPackage) -> Vec<Player> {
    build_world_data_from_package_with_rng(
        package,
        Some(TEST_OPENING_YEAR),
        &definitions::DefinitionSources::embedded_only(),
        &mut StdRng::seed_from_u64(1524),
    )
    .players
}

/// The mean rating of the players generated for `club`.
fn generated_mean(players: &[Player], club: &str) -> f64 {
    let ratings: Vec<f64> = players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(club) && player.id != AUTHORED)
        .map(|player| f64::from(player.ovr))
        .collect();
    assert!(ratings.len() > 10, "{club} has a squad");
    ratings.iter().sum::<f64>() / ratings.len() as f64
}

/// Given the same clubs in one league, and in two,
/// When a career is built from each with the same seed,
/// Then the lower division's strongest club has better players in two and its weakest worse ones:
///      each club is spread around its own division.
#[test]
fn a_package_club_plays_at_the_standard_of_its_division() {
    let (one, two) = (players_of(&package_with(1)), players_of(&package_with(2)));

    let gain = |club| generated_mean(&two, club) - generated_mean(&one, club);

    assert!(gain(LOWER_STRONGEST) > 0.5, "{}", gain(LOWER_STRONGEST));
    assert!(gain(LOWER_WEAKEST) < -0.5, "{}", gain(LOWER_WEAKEST));
}

/// Given the same clubs in one English league, and in two,
/// When a career is built from each with the same seed,
/// Then every player of the one-division nation beside them is the same.
#[test]
fn a_package_nation_of_one_division_does_not_move() {
    let portuguese = |package| {
        let players: Vec<Player> = players_of(&package)
            .into_iter()
            .filter(|player| {
                player
                    .team_id
                    .as_deref()
                    .is_some_and(|club| club.starts_with("pt-"))
            })
            .collect();
        assert!(players.len() > 100, "eight squads");
        serde_json::to_value(players).expect("players serialize")
    };

    assert_eq!(portuguese(package_with(1)), portuguese(package_with(2)));
}

/// Given an authored player at a club whose division is stretched, and not,
/// When a career is built from each with the same seed,
/// Then his attributes, rating and potential are the same.
#[test]
fn a_package_player_keeps_his_rating_in_any_division() {
    let written = |package| {
        let player = players_of(&package)
            .into_iter()
            .find(|player| player.id == AUTHORED)
            .expect("the authored player is in the world");
        (
            serde_json::to_value(&player.attributes).expect("attributes serialize"),
            player.ovr,
            player.potential,
        )
    };

    assert_eq!(written(package_with(1)), written(package_with(2)));
}
