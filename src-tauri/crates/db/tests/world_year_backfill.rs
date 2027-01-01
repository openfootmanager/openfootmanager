//! What a save from before `game_meta.world_year_json` reads as the world's yearly record.

use db::game_database::GameDatabase;
use db::save_manager::SaveManager;
use domain::date::Day;
use domain::{
    edition_archive::CompletedEdition,
    league::League,
    manager::{Manager, ManagerCareerEntry},
    player::{CareerEntry, Player, PlayerAttributes, Position},
    stats::StatsState,
    team::Team,
};
use ofm_core::{
    clock::GameClock,
    end_of_season::{WorldYear, expected_yearly_run},
    game::Game,
};

const ENGLISH_CLUB: &str = "eng-club";
const BRAZILIAN_CLUB: &str = "bra-club";

fn club(id: &str, country: &str) -> Team {
    Team::new(
        id.into(),
        id.into(),
        id.into(),
        country.into(),
        "Town".into(),
        "Ground".into(),
        10_000,
    )
}

fn league(id: &str, country: &str, club: &str) -> League {
    let mut league = League::new(id.into(), id.into(), 2027, &[club.into()]);
    league.country_id = Some(country.into());
    league
}

fn finished(competition: &str, club: &str, season: u32, completed_on: &str) -> CompletedEdition {
    CompletedEdition {
        competition_id: competition.into(),
        season,
        completed_on: completed_on.into(),
        champion_id: club.into(),
        participant_ids: vec![club.into()],
        standings: vec![],
        groups: vec![],
        knockout_rounds: vec![],
        fixtures: vec![],
    }
}

fn attributes() -> PlayerAttributes {
    serde_json::from_value(serde_json::json!({
        "pace": 60, "stamina": 60, "strength": 60, "agility": 60, "passing": 60,
        "shooting": 60, "tackling": 60, "dribbling": 60, "defending": 60, "positioning": 60,
        "vision": 60, "decisions": 60, "composure": 60, "aggression": 60, "teamwork": 60,
        "leadership": 60, "handling": 20, "reflexes": 20, "aerial": 60
    }))
    .unwrap()
}

/// A career that opened at the English club on 1 July 2026, now in Brazil or still in England.
/// Nobody has recorded when the yearly work ran.
fn career(current_club: &str) -> Game {
    let mut manager = Manager::new(
        "manager".into(),
        "Test".into(),
        "Manager".into(),
        "1980-01-01".into(),
        "ENG".into(),
    );
    manager.hire(current_club.into());
    let mut english = ManagerCareerEntry::open(
        ENGLISH_CLUB.into(),
        "English Club".into(),
        "2026-07-01".into(),
    );
    if current_club == BRAZILIAN_CLUB {
        english.end_date = Some("2027-06-15".into());
        manager.career_history = vec![
            english,
            ManagerCareerEntry::open(
                BRAZILIAN_CLUB.into(),
                "Brazilian Club".into(),
                "2027-06-15".into(),
            ),
        ];
    } else {
        manager.career_history = vec![english];
    }
    let mut game = Game::new(
        GameClock::new(Day::from_ymd(2026, 7, 1).unwrap().noon()),
        manager,
        vec![club(ENGLISH_CLUB, "ENG"), club(BRAZILIAN_CLUB, "BR")],
        vec![],
        vec![],
        vec![],
    );
    game.clock.current_date = Day::from_ymd(2027, 9, 1).unwrap().noon();
    game.competitions = vec![
        league("eng-1", "ENG", ENGLISH_CLUB),
        league("bra-1", "BR", BRAZILIAN_CLUB),
    ];
    game
}

/// The English season end of 18 April 2027, with the row it wrote for a player. It was the
/// career's first, so the row says no day the season began on.
fn end_the_english_season(game: &mut Game) {
    game.last_season_rollover_on = Some("2027-04-18".into());
    game.edition_archive
        .push(finished("eng-1", ENGLISH_CLUB, 2026, "2027-04-17"));
    let mut player = Player::new(
        "player".into(),
        "Player".into(),
        "Player".into(),
        "2000-01-01".into(),
        "ENG".into(),
        Position::Midfielder,
        attributes(),
    );
    player.career = [2025, 2026]
        .map(|season| CareerEntry {
            season,
            team_id: ENGLISH_CLUB.into(),
            appearances: 20,
            ..CareerEntry::default()
        })
        .into();
    game.players.push(player);
}

/// The Brazilian season end of 23 February 2028 that ran the yearly work a second time.
fn end_the_brazilian_season(game: &mut Game) {
    game.clock.current_date = Day::from_ymd(2028, 3, 1).unwrap().noon();
    game.last_season_rollover_on = Some("2028-02-23".into());
    game.edition_archive
        .push(finished("bra-1", BRAZILIAN_CLUB, 2027, "2028-02-22"));
    game.players[0].career.push(CareerEntry {
        season: 2027,
        team_id: BRAZILIAN_CLUB.into(),
        appearances: 20,
        season_began_on: Some("2027-04-18".into()),
        ..CareerEntry::default()
    });
}

/// `game` saved, its yearly record emptied as the migration leaves an old save, and loaded.
fn loaded_from_an_old_save(game: &Game) -> Game {
    let dir = tempfile::tempdir().unwrap();
    let id = SaveManager::init(dir.path())
        .unwrap()
        .create_save(game, "Old career")
        .unwrap();
    GameDatabase::open(&dir.path().join(format!("{id}.db")))
        .unwrap()
        .conn()
        .execute("UPDATE game_meta SET world_year_json = '{}'", [])
        .unwrap();
    SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap()
}

/// Given an old save in its first season
/// When it is loaded
/// Then the country of the manager's first club decides the world's year, and no season has ended.
#[test]
fn an_old_save_in_its_first_season_follows_the_managers_first_club() {
    let loaded = loaded_from_an_old_save(&career(BRAZILIAN_CLUB));

    assert_eq!(
        loaded.world_year,
        WorldYear {
            decided_by: Some("ENG".into()),
            known: true,
            ..WorldYear::default()
        }
    );
}

/// Given an old save whose manager never left England, after one season end
/// When it is loaded
/// Then England decided it, under the season it finished, and the rows it wrote are known.
#[test]
fn an_old_save_that_never_moved_keeps_its_own_country() {
    let mut game = career(ENGLISH_CLUB);
    end_the_english_season(&mut game);

    let loaded = loaded_from_an_old_save(&game);

    assert_eq!(
        loaded.world_year,
        WorldYear {
            decided_by: Some("ENG".into()),
            season: Some(2026),
            last_rollover_on: Some("2027-04-18".into()),
            rollover_before_on: None,
            last_rollover_season: Some(2026),
            rollover_before_season: None,
            counts_from: None,
            known: true,
        }
    );
}

/// Given an old save made in Brazil, after an English season end and before a Brazilian one
/// When it is loaded
/// Then England decided the last run, so the Brazilian season end is not taken for another year.
#[test]
fn an_old_save_made_after_a_move_knows_the_country_it_came_from() {
    let mut game = career(BRAZILIAN_CLUB);
    end_the_english_season(&mut game);

    let year = loaded_from_an_old_save(&game).world_year;

    assert_eq!(year.decided_by.as_deref(), Some("ENG"));
    assert_eq!(year.season, Some(2026));
}

/// Given an old save without the day of its last season end, whose manager moved from England to
///       Brazil, finished the season there on 6 December 2027 and was then sacked
/// When it is loaded in January
/// Then the yearly work counts from that December: it is not owed again since July.
#[test]
fn an_old_save_of_a_manager_out_of_work_knows_its_last_season_end() {
    let mut game = career(BRAZILIAN_CLUB);
    game.edition_archive
        .push(finished("bra-1", BRAZILIAN_CLUB, 2027, "2027-12-06"));
    game.manager.fire("2027-12-20");
    game.clock.current_date = Day::from_ymd(2028, 1, 10).unwrap().noon();

    let loaded = loaded_from_an_old_save(&game);

    assert_eq!(
        loaded.last_season_rollover_on.as_deref(),
        Some("2027-12-06")
    );
    assert_eq!(loaded.world_year.decided_by.as_deref(), Some("BR"));
    assert_eq!(loaded.world_year.season, Some(2027));
}

/// Given an old save whose manager moved to Brazil on the day of the last season end
/// When it is loaded
/// Then Brazil decided it when the new club was given a finish that day, as only a season end after
///      the move does, and England when it was not.
#[test]
fn an_old_save_with_a_move_on_the_season_ends_day_knows_which_came_first() {
    for (finish_at_the_new_club, decided_by) in [(Some(3), "BR"), (None, "ENG")] {
        let mut game = career(BRAZILIAN_CLUB);
        end_the_english_season(&mut game);
        let [english, brazilian] = game.manager.career_history.as_mut_slice() else {
            panic!("two spells");
        };
        english.end_date = Some("2027-04-18".into());
        brazilian.start_date = "2027-04-18".into();
        brazilian.best_league_position = finish_at_the_new_club;

        let year = loaded_from_an_old_save(&game).world_year;

        assert_eq!(year.decided_by.as_deref(), Some(decided_by));
    }
}

/// What the first twelve months count from in an old save of 1 December 2027, still in its first
/// season, whose clock started on 1 July 2026. `None` is that day.
fn counts_from(first_club_on: &str, gates_from: Option<&str>) -> Option<String> {
    let mut game = career(ENGLISH_CLUB);
    game.manager.career_history[0].start_date = first_club_on.into();
    game.gate_settled_from = gates_from.map(str::to_string);
    game.clock.current_date = Day::from_ymd(2027, 12, 1).unwrap().noon();
    loaded_from_an_old_save(&game).world_year.counts_from
}

/// Given an old save of a career opened on 20 November 2027 in a world exported from another, which
///       holds the day it pays gates from, or is from before that was kept, or whose manager had a
///       club in that world from its first day
/// When it is loaded
/// Then its first twelve months count from the last 1 July before it opened.
#[test]
fn an_old_save_of_a_world_exported_in_its_second_year_counts_from_its_own_opening() {
    for (first_club_on, gates_from) in [
        ("2027-11-20", Some("2027-11-20")),
        ("2027-11-20", None),
        ("2026-07-01", Some("2027-11-20")),
    ] {
        let counted = counts_from(first_club_on, gates_from);

        assert_eq!(
            counted.as_deref(),
            Some("2027-07-01"),
            "{first_club_on} {gates_from:?}"
        );
    }
}

/// Given an old save whose first season has gone on for 17 months, with gates paid from its first
///       day or from no day on record
/// When it is loaded
/// Then its first twelve months count from the career's first day: its manager was there.
#[test]
fn an_old_save_in_a_long_first_season_counts_from_its_first_day() {
    for gates_from in [Some("2026-07-01"), None] {
        assert_eq!(
            counts_from("2026-07-01", gates_from),
            None,
            "{gates_from:?}"
        );
    }
}

/// Given an old save in which the Brazilian season end has already run the yearly work again
/// When it is loaded
/// Then it goes on from that run, and the rows it wrote are told apart by the day they began.
#[test]
fn an_old_save_with_two_season_ends_goes_on_from_the_last() {
    let mut game = career(BRAZILIAN_CLUB);
    end_the_english_season(&mut game);
    end_the_brazilian_season(&mut game);

    let loaded = loaded_from_an_old_save(&game);

    assert_eq!(
        loaded.world_year,
        WorldYear {
            decided_by: Some("BR".into()),
            season: Some(2027),
            last_rollover_on: Some("2028-02-23".into()),
            rollover_before_on: Some("2027-04-18".into()),
            last_rollover_season: Some(2027),
            rollover_before_season: None,
            counts_from: None,
            known: true,
        }
    );
}

/// Given an old save whose manager's former club is in no league any more
/// When it is loaded
/// Then the country whose season end is the user's now decides, as it did before.
#[test]
fn an_old_save_without_the_former_clubs_league_follows_the_current_one() {
    let mut game = career(BRAZILIAN_CLUB);
    end_the_english_season(&mut game);
    game.competitions.retain(|league| league.id == "bra-1");

    let year = loaded_from_an_old_save(&game).world_year;

    assert_eq!(year.decided_by.as_deref(), Some("BR"));
}

/// Given a career begun in England in July whose manager moved to Brazil, where the season ended in
///       December, before the world's first yearly work was due
/// When it is saved and loaded
/// Then that season end is not taken for a yearly run, which would put the first off by five months.
#[test]
fn a_season_end_without_the_yearly_work_is_not_taken_for_it_on_load() {
    let mut game = career(BRAZILIAN_CLUB);
    game.edition_archive
        .push(finished("bra-1", BRAZILIAN_CLUB, 2026, "2026-12-05"));
    game.world_year = WorldYear {
        decided_by: Some("ENG".into()),
        last_rollover_on: Some("2026-12-06".into()),
        last_rollover_season: Some(2026),
        counts_from: Some("2026-07-01".into()),
        known: true,
        ..WorldYear::default()
    };

    let loaded = saved_and_loaded(&game);

    assert_eq!(loaded.last_season_rollover_on, None);
    assert_eq!(loaded.world_year, game.world_year);
}

/// A career begun in England whose manager moved to Brazil in June, before the world's first yearly
/// work was due. Brazil had finished a season in December, without him.
fn moved_after_brazils_season_end(counts_from: Option<&str>) -> Game {
    let mut game = career(BRAZILIAN_CLUB);
    game.clock.current_date = Day::from_ymd(2027, 6, 20).unwrap().noon();
    game.edition_archive
        .push(finished("bra-1", BRAZILIAN_CLUB, 2026, "2026-12-05"));
    game.world_year = WorldYear {
        decided_by: Some("ENG".into()),
        counts_from: counts_from.map(str::to_string),
        known: true,
        ..WorldYear::default()
    };
    game
}

/// Given a manager who moved in the first season to a country whose season had already ended
/// When the career is saved and loaded
/// Then that season end is not taken for a yearly run, and the first is due on the same day.
#[test]
fn a_season_end_from_before_the_move_is_not_taken_for_a_yearly_run_on_load() {
    let game = moved_after_brazils_season_end(Some("2026-07-01"));

    let loaded = saved_and_loaded(&game);

    assert_eq!(loaded.last_season_rollover_on, None);
    assert_eq!(loaded.world_year, game.world_year);
    assert_eq!(expected_yearly_run(&loaded), expected_yearly_run(&game));
}

/// Given the same move in a career whose record was worked out from an older save, in its first
///       season, and says no day to count from
/// When it is saved and loaded
/// Then that season end is not taken for a yearly run there either.
#[test]
fn a_record_worked_out_from_an_older_save_takes_no_season_end_from_before_the_move() {
    let game = moved_after_brazils_season_end(None);

    let loaded = saved_and_loaded(&game);

    assert_eq!(loaded.last_season_rollover_on, None);
    assert_eq!(loaded.world_year, game.world_year);
}

/// Given a career opened without a club, whose manager has since taken one whose league had ended a
///       season in December
/// When it is saved and loaded
/// Then that season end is not taken for a yearly run: the record was kept from the first day.
#[test]
fn a_first_club_taken_late_does_not_bring_a_yearly_run_to_a_kept_record() {
    let mut game = moved_after_brazils_season_end(Some("2026-07-01"));
    game.manager.career_history.remove(0);

    let loaded = saved_and_loaded(&game);

    assert_eq!(loaded.last_season_rollover_on, None);
    assert_eq!(loaded.world_year, game.world_year);
}

/// Given a record worked out from an older save whose manager had never had a club, and who has
///       since taken one whose league had ended a season in December
/// When the career is saved and loaded
/// Then that season end gives the day of the last run, which the record could not know.
#[test]
fn a_managers_first_club_still_tells_an_older_save_its_last_season_end() {
    let mut game = moved_after_brazils_season_end(None);
    game.manager.career_history.remove(0);

    let loaded = saved_and_loaded(&game);

    assert_eq!(
        loaded.last_season_rollover_on.as_deref(),
        Some("2026-12-05")
    );
}

fn saved_and_loaded(game: &Game) -> Game {
    let dir = tempfile::tempdir().unwrap();
    let id = SaveManager::init(dir.path())
        .unwrap()
        .create_save(game, "Career")
        .unwrap();
    SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap()
}

/// Given a career whose record names every part of the world's year
/// When it is saved and a fresh reader loads it
/// Then the save itself holds the record, and the career has it back unchanged.
#[test]
fn the_worlds_year_survives_a_save() {
    let mut game = career(BRAZILIAN_CLUB);
    game.last_season_rollover_on = Some("2028-04-18".into());
    game.world_year = WorldYear {
        decided_by: None,
        season: Some(2027),
        last_rollover_on: Some("2028-02-23".into()),
        rollover_before_on: Some("2027-04-18".into()),
        last_rollover_season: Some(2026),
        rollover_before_season: Some(2025),
        counts_from: Some("2026-07-01".into()),
        known: true,
    };
    let dir = tempfile::tempdir().unwrap();
    let id = SaveManager::init(dir.path())
        .unwrap()
        .create_save_with_stats(&game, &StatsState::default(), "Career")
        .unwrap();

    let stored: String = GameDatabase::open(&dir.path().join(format!("{id}.db")))
        .unwrap()
        .conn()
        .query_row("SELECT world_year_json FROM game_meta", [], |row| {
            row.get(0)
        })
        .unwrap();
    let loaded = SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap();

    assert_eq!(
        serde_json::from_str::<WorldYear>(&stored).unwrap(),
        game.world_year
    );
    assert_eq!(loaded.world_year, game.world_year);
}
