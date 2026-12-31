//! A package's clubs play at the standard of the division its leagues put them in (#1524), through
//! the builder a career uses.

use std::collections::BTreeMap;

use super::*;
use crate::finances::MIN_OPENING_RUNWAY_WEEKS;
use crate::world::build::{PastHistory, build_game_from_world_data};
use crate::world::ladder::is_ladder_table;
use crate::world::test_fixtures::unemployed_manager;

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

/// The world a career builds from `package`, always from the same seed.
fn world_of(package: &package::WorldPackage) -> WorldData {
    build_world_data_from_package_with_rng(
        package,
        Some(TEST_OPENING_YEAR),
        &definitions::DefinitionSources::embedded_only(),
        &mut StdRng::seed_from_u64(1524),
    )
}

fn players_of(package: &package::WorldPackage) -> Vec<Player> {
    world_of(package).players
}

/// The clubs of each league table a career opens with in `world`, a nation's from the top down.
fn career_leagues(world: WorldData) -> Vec<HashSet<String>> {
    let clock = GameClock::new(
        crate::world::start_date_for_year(TEST_OPENING_YEAR as i32)
            .expect("a valid start year")
            .into(),
    );
    let history = PastHistory {
        start_year: TEST_OPENING_YEAR as i32,
        depth_years: 0,
    };
    let (game, _) = build_game_from_world_data(
        clock,
        unemployed_manager(),
        history,
        world,
        ReputationBasis::Stored,
    );
    let mut leagues: Vec<_> = game
        .competitions
        .iter()
        .filter(|league| is_ladder_table(league))
        .collect();
    leagues.sort_by_key(|league| league.priority);
    leagues
        .into_iter()
        .map(|league| league.participant_ids.iter().cloned().collect())
        .collect()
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

/// Given a club of little money whose author wrote all its players, on low wages, in a division
///       that is stretched, and not,
/// When a career is built from each with the same seed,
/// Then it opens with the same cash: sixteen weeks of what its own players and staff are paid, and
///      nothing for the generated players its author replaced.
#[test]
fn a_fully_authored_clubs_cash_does_not_depend_on_its_division() {
    let opening = |english_leagues| {
        let mut package = package_with(english_leagues);
        package.players = authored_squad(2, 4, 11, 11);
        for player in &mut package.players {
            player.club = LOWER_STRONGEST.to_string();
            player.overall = Some(40);
            player.potential = Some(40);
        }
        for team in &mut package.teams {
            team.finance_range = Some([1_000, 1_000]);
        }
        let world = world_of(&package);
        let paid_by = |team_id: &Option<String>| team_id.as_deref() == Some(LOWER_STRONGEST);
        let players: i64 = world
            .players
            .iter()
            .filter(|player| paid_by(&player.team_id))
            .map(|player| i64::from(player.wage()))
            .sum();
        let staff: i64 = world
            .staff
            .iter()
            .filter(|member| paid_by(&member.team_id))
            .map(|member| i64::from(member.wage))
            .sum();
        let club = world
            .teams
            .iter()
            .find(|team| team.id == LOWER_STRONGEST)
            .expect("the club is in the world");
        (club.finance, (players + staff) * MIN_OPENING_RUNWAY_WEEKS)
    };

    let (one, owed_in_one) = opening(1);
    let (two, owed_in_two) = opening(2);

    assert_eq!((one, two), (owed_in_one, owed_in_two));
    assert_eq!(one, two);
}

/// Given a package of forty clubs whose only competition is a cup for a country with none,
/// When a career is built from it,
/// Then each club was placed in the league it really plays in, of the two the career makes up.
#[test]
fn a_package_with_no_playable_competition_is_placed_as_its_career_plays() {
    let mut package = package_with(1);
    package.players.clear();
    package.teams = (0..40)
        .map(|index| {
            let mut team = package.teams[0].clone();
            team.id = format!("eng-{index}");
            team.reputation_range = Some([900 - 10 * index, 900 - 10 * index]);
            team
        })
        .collect();
    package.competitions = serde_json::from_value(serde_json::json!([{
        "id": "optional-cup", "name": "Optional Cup", "type": "Cup", "scope": "Domestic",
        "countryId": "ZZZ", "format": { "kind": "Knockout" },
        "participants": { "selector": { "kind": "allInCountry", "country": "ZZZ" } },
    }]))
    .expect("the cup deserializes");

    let places = division_places_of_package(&package);
    let leagues = career_leagues(world_of(&package));

    assert_eq!(leagues.len(), 2);
    for (level, league) in leagues.iter().enumerate() {
        let placed: HashSet<String> = package
            .teams
            .iter()
            .zip(&places)
            .filter(|(_, place)| {
                place
                    .as_ref()
                    .is_some_and(|place| place.level == level as u32)
            })
            .map(|(team, _)| team.id.clone())
            .collect();
        assert_eq!(&placed, league, "level {level}");
    }
}

/// Given a player's own nations file that names England twice, as `ENG` and as `eng`, with one
///       division of twenty clubs each,
/// When a career is built from it,
/// Then the clubs were placed in the two leagues of twenty the career makes of them, not in one
///      league each.
#[test]
fn a_nation_named_twice_is_placed_as_the_one_its_career_makes_of_it() {
    let sources = definitions::DefinitionSources::embedded_only();
    let mut config = WorldGenConfig::standard();
    config.opening_year = Some(TEST_OPENING_YEAR);
    config.nations.retain(|nation| nation.code == "ENG");
    config.nations[0].tiers = 1;
    let mut again = config.nations[0].clone();
    again.code = "eng".to_string();
    config.nations.push(again);

    let defs = clubs::generate_club_defs(&config, &mut StdRng::seed_from_u64(1524));
    let mut placed: BTreeMap<(String, u32), usize> = BTreeMap::new();
    for place in clubs::division_places(&defs).into_iter().flatten() {
        *placed.entry((place.pyramid, place.level)).or_default() += 1;
    }
    let leagues = career_leagues(generate_world_data_seeded_with(1524, &config, &sources));

    let sizes: Vec<usize> = leagues.iter().map(HashSet::len).collect();
    assert_eq!(sizes, [20, 20]);
    let divisions = (0..).map(|level| ("ENG".to_string(), level));
    assert_eq!(placed, divisions.zip(sizes).collect());
}
