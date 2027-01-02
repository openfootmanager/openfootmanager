use domain::league::{Fixture, FixtureStatus, League, MatchResult};
use domain::manager::Manager;
use ofm_core::clock::GameClock;
use ofm_core::edition_archive::archive_completed_edition;
use ofm_core::game::Game;

/// Alpha beat Beta and drew the return yesterday. The new table has Beta first.
pub fn renewed_league() -> Game {
    let clock = GameClock::new("2026-09-01T00:00:00Z".parse().unwrap());
    let manager = Manager::new(
        "manager".into(),
        "A".into(),
        "B".into(),
        "1980-01-01".into(),
        "ENG".into(),
    );
    let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
    let clubs = vec![String::from("beta"), String::from("alpha")];
    let division = |season| League::new("division".into(), "Division".into(), season, &clubs);
    let mut old = division(2026);
    for (id, date, home, away, goals) in [
        ("first", "2026-09-01", 1_usize, 0_usize, 1),
        ("return", "2026-09-02", 0, 1, 0),
    ] {
        old.fixtures.push(Fixture {
            id: id.into(),
            competition_id: old.id.clone(),
            date: date.into(),
            home_team_id: clubs[home].clone(),
            away_team_id: clubs[away].clone(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: goals,
                report: (goals == 0).then(Default::default),
                ..Default::default()
            }),
            ..Default::default()
        });
        old.standings[home].record_result(goals, 0);
        old.standings[away].record_result(0, goals);
    }
    archive_completed_edition(&mut game.edition_archive, &old).unwrap();
    game.competitions.push(division(2027));
    game.clock.advance_days(2);
    game
}
