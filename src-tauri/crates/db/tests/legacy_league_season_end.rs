//! The season end of a career saved with a single league, from before a competition listed its clubs.

use db::game_database::GameDatabase;
use db::save_manager::SaveManager;
use domain::{
    date::Day,
    league::{Fixture, FixtureStatus, League, MatchResult, StandingEntry},
    manager::Manager,
    team::Team,
};
use ofm_core::{clock::GameClock, end_of_season::process_end_of_season, game::Game};

const LEAGUE: &str = "old-league";
const USERS_CLUB: &str = "users-club";
const RIVAL: &str = "rival";

fn manager(id: &str, club: &str) -> Manager {
    let mut manager = Manager::new(
        id.into(),
        id.into(),
        "Surname".into(),
        "1980-01-01".into(),
        "ENG".into(),
    );
    manager.hire(club.into());
    manager
}

fn club(id: &str) -> Team {
    Team::new(
        id.into(),
        id.into(),
        id.into(),
        "ENG".into(),
        "Town".into(),
        "Ground".into(),
        10_000,
    )
}

/// The rival's home win or away win over the user's club, 2-0 either way.
fn won_by_the_rival(id: &str, date: &str, rival_at_home: bool) -> Fixture {
    let (home, away, home_goals, away_goals) = if rival_at_home {
        (RIVAL, USERS_CLUB, 2, 0)
    } else {
        (USERS_CLUB, RIVAL, 0, 2)
    };
    Fixture {
        id: id.into(),
        competition_id: LEAGUE.into(),
        matchday: 1,
        date: date.into(),
        home_team_id: home.into(),
        away_team_id: away.into(),
        status: FixtureStatus::Completed,
        result: Some(MatchResult {
            home_goals,
            away_goals,
            report: Some(Default::default()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// A career the day after the last match of its only league, which lists no clubs of its own. The
/// rival has won both matches.
fn at_the_end_of_the_season() -> Game {
    let mut rival = StandingEntry::new(RIVAL.into());
    let mut users = StandingEntry::new(USERS_CLUB.into());
    for _ in 0..2 {
        rival.record_result(2, 0);
        users.record_result(0, 2);
    }
    let league = League {
        id: LEAGUE.into(),
        name: "Old League".into(),
        season: 2026,
        fixtures: vec![
            won_by_the_rival("first", "2027-05-08", true),
            won_by_the_rival("second", "2027-05-15", false),
        ],
        standings: vec![users, rival],
        ..League::default()
    };
    let mut clock = GameClock::new(Day::from_ymd(2026, 7, 1).unwrap().noon());
    clock.current_date = Day::from_ymd(2027, 5, 16).unwrap().noon();
    let mut rivals_club = club(RIVAL);
    rivals_club.manager_id = Some("rivals-manager".into());
    let mut game = Game::new(
        clock,
        manager("user", USERS_CLUB),
        vec![club(USERS_CLUB), rivals_club],
        vec![],
        vec![],
        vec![],
    );
    game.managers.push(manager("rivals-manager", RIVAL));
    game.league = Some(league);
    game
}

/// `game` saved, changed by `sql` into what an older version wrote, and loaded.
fn loaded_after(game: &Game, sql: &str) -> Game {
    let dir = tempfile::tempdir().unwrap();
    let id = SaveManager::init(dir.path())
        .unwrap()
        .create_save(game, "Old career")
        .unwrap();
    GameDatabase::open(&dir.path().join(format!("{id}.db")))
        .unwrap()
        .conn()
        .execute_batch(sql)
        .unwrap();
    SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap()
}

/// Given a career saved with a single league and no competitions, its season played out
/// When it is loaded and the season ends
/// Then the finished season is in the archive, won by the rival.
#[test]
fn a_single_league_from_an_old_save_keeps_its_finished_season() {
    let mut game = loaded_after(&at_the_end_of_the_season(), "DELETE FROM competitions;");

    process_end_of_season(&mut game);

    let finished: Vec<_> = game
        .edition_archive
        .iter()
        .map(|edition| {
            (
                edition.competition_id.as_str(),
                edition.season,
                edition.champion_id.as_str(),
            )
        })
        .collect();
    assert_eq!(finished, [(LEAGUE, 2026, RIVAL)]);
}

/// Given the same career
/// When it is loaded and the season ends
/// Then the rival's manager has the two matches and the title on record.
#[test]
fn a_single_league_from_an_old_save_credits_its_managers() {
    let mut game = loaded_after(&at_the_end_of_the_season(), "DELETE FROM competitions;");

    process_end_of_season(&mut game);

    let rivals_manager = game
        .managers
        .iter()
        .find(|manager| manager.id == "rivals-manager")
        .expect("the rival's manager");
    let record = &rivals_manager.career_stats;
    assert_eq!((record.matches_managed, record.trophies), (2, 1));
}

/// Given the same career saved again by a version that made its league a competition and left the
///       list of clubs empty
/// When it is loaded
/// Then the league lists the clubs of its table.
#[test]
fn a_competition_saved_without_its_clubs_takes_them_from_its_table() {
    let mut game = at_the_end_of_the_season();
    game.promote_legacy_league();

    let loaded = loaded_after(
        &game,
        "UPDATE competitions SET participant_ids_json = '[]';",
    );

    assert_eq!(loaded.competitions[0].participant_ids, [USERS_CLUB, RIVAL]);
}
