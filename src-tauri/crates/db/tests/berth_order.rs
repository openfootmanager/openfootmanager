use chrono::{TimeZone, Utc};
use db::save_manager::SaveManager;
use domain::league::{FixtureStatus, MatchResult};
use domain::manager::Manager;
use domain::team::Team;
use ofm_core::clock::GameClock;
use ofm_core::end_of_season::{advance_to_next_season, is_season_complete};
use ofm_core::game::Game;
use ofm_core::generator::{
    CompetitionDefinitionFile, WorldData, resolve_definitions, validate_definitions_for_world,
};
use serde_json::json;

fn career(top_id: &str) -> Game {
    let file: CompetitionDefinitionFile = serde_json::from_value(json!({"competitions": [
        {"id":top_id, "name":"Zulu", "type":"League", "scope":"Domestic", "countryId":"ENG",
         "priority":1, "format":{"kind":"LeagueTable"}, "participants":{"explicit":["a1","a2","a3","a4"]}},
        {"id":"b", "name":"Alpha", "type":"League", "scope":"Domestic", "countryId":"ENG",
         "priority":1, "format":{"kind":"LeagueTable"}, "participants":{"explicit":["b1","b2","b3","b4"]},
         "berths":[{"target":top_id,"rule":{"kind":"positionRange","from":1,"to":3}}]},
        {"id":"c", "name":"Third", "type":"League", "scope":"Domestic", "countryId":"ENG",
         "priority":2, "format":{"kind":"LeagueTable"}, "participants":{"explicit":["c1","c2","c3","c4"]},
         "berths":[{"target":"b","rule":{"kind":"positionRange","from":1,"to":2}}]}
    ]})).unwrap();
    let teams = file
        .competitions
        .iter()
        .flat_map(|division| division.participants.explicit.as_ref().unwrap())
        .map(|id| {
            Team::new(
                id.clone(),
                format!("{id} FC"),
                id.clone(),
                "ENG".into(),
                "City".into(),
                "Stadium".into(),
                10_000,
            )
        })
        .collect();
    let world = WorldData {
        teams,
        ..Default::default()
    };
    let errors = validate_definitions_for_world(&file, &world);
    assert!(errors.is_empty(), "{errors:?}");
    let start = Utc.with_ymd_and_hms(2030, 7, 1, 12, 0, 0).unwrap();
    let divisions = resolve_definitions(&file, &world, 2030, start.into());
    let mut manager = Manager::new(
        "mgr".into(),
        "A".into(),
        "B".into(),
        "1980-01-01".into(),
        "ENG".into(),
    );
    manager.hire("b3".into());
    let mut game = Game::new(
        GameClock::new(start),
        manager,
        world.teams,
        vec![],
        vec![],
        vec![],
    );
    game.seed = 1729;
    game.competitions = divisions;
    game
}

// The lower numbered club always wins, home and away. Only the return legs
// are left to play after the save, so the first leg's points must come from disk.
fn play_through(game: &mut Game, matchday: u32) {
    for league in &mut game.competitions {
        for fixture in &mut league.fixtures {
            if fixture.matchday > matchday || fixture.status != FixtureStatus::Scheduled {
                continue;
            }
            let home_goals = u8::from(fixture.home_team_id < fixture.away_team_id);
            let away_goals = 1 - home_goals;
            for row in &mut league.standings {
                if row.team_id == fixture.home_team_id {
                    row.record_result(home_goals, away_goals);
                } else if row.team_id == fixture.away_team_id {
                    row.record_result(away_goals, home_goals);
                }
            }
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals,
                away_goals,
                ..Default::default()
            });
        }
    }
    game.sync_legacy_league();
}

fn ids(game: &Game) -> Vec<&str> {
    game.competitions
        .iter()
        .map(|league| league.id.as_str())
        .collect()
}

fn roll_over(game: &mut Game) {
    play_through(game, 6);
    game.clock.current_date = Utc.with_ymd_and_hms(2031, 5, 20, 12, 0, 0).unwrap();
    advance_to_next_season(game).unwrap();
}

fn finish(game: &mut Game) -> [Vec<String>; 3] {
    roll_over(game);
    ["a", "b", "c"].map(|id| game.competition_by_id(id).unwrap().participant_ids.clone())
}

fn reload(original: &Game) -> Game {
    let saves = tempfile::tempdir().unwrap();
    let id = SaveManager::init(saves.path())
        .unwrap()
        .create_save(original, "Divisions")
        .unwrap();
    SaveManager::init(saves.path())
        .unwrap()
        .load_game(&id)
        .unwrap()
}

/// Given a career halfway through a package season with two equal-priority targets,
/// when a fresh reader loads it in name order and both careers finish,
/// then the same clubs move in both directions as in uninterrupted play.
#[test]
fn saving_and_reloading_does_not_change_which_clubs_go_up_or_down() {
    let mut original = career("a");
    play_through(&mut original, 3);
    original.clock.current_date = Utc.with_ymd_and_hms(2030, 8, 16, 12, 0, 0).unwrap();
    assert!(!is_season_complete(&original));
    assert_eq!(ids(&original), ["a", "b", "c"]);

    let mut loaded = reload(&original);
    assert_eq!(ids(&loaded), ["b", "a", "c"]);
    assert_eq!(loaded.competitions[0].sorted_standings()[0].points, 9);
    assert!(!is_season_complete(&loaded));

    let middle = json!({"promotion":[1,2,3], "relegation":[4]});
    for (game, index) in [(&original, 1usize), (&loaded, 0)] {
        let payload = serde_json::to_value(game).unwrap();
        assert_eq!(payload["competitions"][index]["zones"], middle);
    }

    let uninterrupted = finish(&mut original);
    assert_eq!(uninterrupted[0], ["a1", "b1", "b2", "b3"]);
    assert_eq!(uninterrupted[1], ["a2", "a3", "a4", "c1"]);
    assert_eq!(uninterrupted[2], ["c2", "c3", "c4", "b4"]);
    assert_eq!(finish(&mut loaded), uninterrupted);
}

// Construct the registrations directly: legacy saves do not pass through today's package rules.
fn sibling_career(clubs: [&str; 4]) -> Game {
    let mut game = career("a");
    let mut place = game.competitions[1].berths[0].clone();
    place.rule = domain::league::BerthRule::PositionRange { from: 1, to: 1 };
    game.competitions[1].berths = vec![place.clone()];
    let sibling = &mut game.competitions[2];
    sibling.berths = vec![place];
    sibling.participant_ids = clubs.map(String::from).into();
    ofm_core::schedule::regenerate_league_for_season(
        sibling,
        2030,
        Utc.with_ymd_and_hms(2030, 8, 1, 0, 0, 0)
            .unwrap()
            .date_naive()
            .into(),
    );
    game.teams
        .retain(|team| !team.id.starts_with('c') || clubs.contains(&team.id.as_str()));
    play_through(&mut game, 3);
    game.clock.current_date = Utc.with_ymd_and_hms(2030, 8, 16, 12, 0, 0).unwrap();
    game
}

/// Given an old save with a shared leader in otherwise separate groups,
/// when a fresh reader finishes its season, then the unsafe exchange leaves every roster intact.
#[test]
fn a_reloaded_career_with_partial_overlap_can_finish_the_season() {
    let original = sibling_career(["b1", "c2", "c3", "c4"]);
    let mut loaded = reload(&original);
    assert!(!is_season_complete(&loaded));
    let [top, north, south] = finish(&mut loaded);
    assert_eq!(top, ["a1", "a2", "a3", "a4"]);
    assert_eq!(north, ["b1", "b2", "b3", "b4"]);
    assert_eq!(south, ["b1", "c2", "c3", "c4"]);
    assert!(!is_season_complete(&loaded));
}

/// Given a split division saved halfway through both tables,
/// when a fresh reader finishes the season, then the double winner swaps once on both halves.
#[test]
fn reloading_preserves_one_place_for_a_double_champion() {
    let mut original = sibling_career(["b1", "b2", "b3", "b4"]);
    let mut loaded = reload(&original);
    assert_ne!(ids(&original), ids(&loaded));
    let uninterrupted = finish(&mut original);
    assert_eq!(uninterrupted[0], ["a1", "a2", "a3", "b1"]);
    assert_eq!(uninterrupted[1], ["b2", "b3", "b4", "a4"]);
    assert_eq!(uninterrupted[2], uninterrupted[1]);
    assert_eq!(finish(&mut loaded), uninterrupted);
}

/// Given two tied divisions whose names and ids put the lower one first,
/// when the original and a fresh midseason reload finish,
/// then each champion earns its own division's prize and only the top title counts.
#[test]
fn a_reload_keeps_each_tied_divisions_prize_and_title() {
    use domain::team::FinancialTransactionKind;

    let mut original = career("premier");
    play_through(&mut original, 3);
    original.clock.current_date = Utc.with_ymd_and_hms(2030, 8, 16, 12, 0, 0).unwrap();
    let mut loaded = reload(&original);
    assert_eq!(ids(&original), ["premier", "b", "c"]);
    assert_eq!(ids(&loaded), ["b", "premier", "c"]);
    for game in [&mut original, &mut loaded] {
        roll_over(game);
        for (club, expected) in [("a1", 5_000_000), ("b1", 2_500_000), ("c1", 1_250_000)] {
            let team = game.teams.iter().find(|team| team.id == club).unwrap();
            let prizes: Vec<_> = team
                .financial_ledger
                .iter()
                .filter(|entry| matches!(entry.kind, FinancialTransactionKind::PrizeMoney))
                .map(|entry| entry.amount)
                .collect();
            assert_eq!(prizes, [expected], "{club}");
        }
        let champions = ofm_core::hall_of_fame::hall_of_fame_champions(game);
        assert_eq!(champions.len(), 1);
        assert_eq!(champions[0].team_id, "a1");
    }
}
