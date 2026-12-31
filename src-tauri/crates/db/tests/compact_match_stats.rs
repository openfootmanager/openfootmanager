//! An older save's match statistics survive the move to the compact tables (#805): every row, in
//! the order it was recorded, and the save as it was when the move cannot finish.
//!
//! The rows are written and read here in the old tables' own SQL, so the expected values never pass
//! through the code under test.

use std::path::{Path, PathBuf};

use db::game_database::GameDatabase;
use db::migrations::all_migrations;
use db::repositories::stats_repo::{load_stats_state, persist_stats_state};
use db::save_manager::SaveManager;
use domain::league::FixtureCompetition;
use domain::stats::{PlayerMatchStatsRecord, StatsState, TeamMatchStatsRecord};
use rusqlite::{Connection, params};

/// The last version with a player's whole match spelled out in each row.
const SPELLED_OUT: usize = 70;
const COMPACT_SQL: &str = include_str!("../src/sql/v071_compact_match_stats.sql");

/// An older save holding `rows`, in `dir`.
fn older_save(dir: &Path, rows: &StatsState) -> PathBuf {
    let path = dir.join("older.db");
    let mut conn = Connection::open(&path).unwrap();
    all_migrations().to_version(&mut conn, SPELLED_OUT).unwrap();
    let tx = conn.transaction().unwrap();
    for row in rows.player_matches() {
        tx.prepare_cached(
            "INSERT INTO player_match_stats VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        )
        .unwrap()
        .execute(params![
            row.fixture_id,
            row.season,
            row.matchday,
            row.date,
            stored(&row.competition),
            row.player_id,
            row.team_id,
            row.opponent_team_id,
            row.home_team_id,
            row.away_team_id,
            row.home_goals,
            row.away_goals,
            row.minutes_played,
            row.goals,
            row.assists,
            row.shots,
            row.shots_on_target,
            row.passes_completed,
            row.passes_attempted,
            row.tackles_won,
            row.interceptions,
            row.fouls_committed,
            row.yellow_cards,
            row.red_cards,
            row.rating,
        ])
        .unwrap();
    }
    for row in rows.team_matches() {
        tx.prepare_cached(
            "INSERT INTO team_match_stats VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
        )
        .unwrap()
        .execute(params![
            row.fixture_id,
            row.season,
            row.matchday,
            row.date,
            stored(&row.competition),
            row.team_id,
            row.opponent_team_id,
            row.home_team_id,
            row.away_team_id,
            row.goals_for,
            row.goals_against,
            row.possession_pct,
            row.shots,
            row.shots_on_target,
            row.passes_completed,
            row.passes_attempted,
            row.tackles_won,
            row.interceptions,
            row.fouls_committed,
            row.yellow_cards,
            row.red_cards,
        ])
        .unwrap();
    }
    tx.commit().unwrap();
    path
}

fn stored(competition: &FixtureCompetition) -> &'static str {
    match competition {
        FixtureCompetition::Cup => "Cup",
        FixtureCompetition::Friendly => "Friendly",
        _ => "League",
    }
}

fn read(name: &str) -> FixtureCompetition {
    match name {
        "Cup" => FixtureCompetition::Cup,
        "Friendly" => FixtureCompetition::Friendly,
        "League" => FixtureCompetition::League,
        other => panic!("a competition this test does not know: {other}"),
    }
}

/// What the old tables of `path` hold, in the order recorded.
fn spelled_out_rows(path: &Path) -> StatsState {
    let conn = Connection::open(path).unwrap();
    let player_matches = conn
        .prepare(
            "SELECT fixture_id, season, matchday, date, competition, player_id, team_id,
                    opponent_team_id, home_team_id, away_team_id, home_goals, away_goals,
                    minutes_played, goals, assists, shots, shots_on_target, passes_completed,
                    passes_attempted, tackles_won, interceptions, fouls_committed, yellow_cards,
                    red_cards, rating
             FROM player_match_stats ORDER BY rowid",
        )
        .unwrap()
        .query_map([], |row| {
            Ok(PlayerMatchStatsRecord {
                fixture_id: row.get(0)?,
                season: row.get(1)?,
                matchday: row.get(2)?,
                date: row.get(3)?,
                competition: read(&row.get::<_, String>(4)?),
                player_id: row.get(5)?,
                team_id: row.get(6)?,
                opponent_team_id: row.get(7)?,
                home_team_id: row.get(8)?,
                away_team_id: row.get(9)?,
                home_goals: row.get(10)?,
                away_goals: row.get(11)?,
                minutes_played: row.get(12)?,
                goals: row.get(13)?,
                assists: row.get(14)?,
                shots: row.get(15)?,
                shots_on_target: row.get(16)?,
                passes_completed: row.get(17)?,
                passes_attempted: row.get(18)?,
                tackles_won: row.get(19)?,
                interceptions: row.get(20)?,
                fouls_committed: row.get(21)?,
                yellow_cards: row.get(22)?,
                red_cards: row.get(23)?,
                rating: row.get(24)?,
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let team_matches = conn
        .prepare(
            "SELECT fixture_id, season, matchday, date, competition, team_id, opponent_team_id,
                    home_team_id, away_team_id, goals_for, goals_against, possession_pct, shots,
                    shots_on_target, passes_completed, passes_attempted, tackles_won,
                    interceptions, fouls_committed, yellow_cards, red_cards
             FROM team_match_stats ORDER BY rowid",
        )
        .unwrap()
        .query_map([], |row| {
            Ok(TeamMatchStatsRecord {
                fixture_id: row.get(0)?,
                season: row.get(1)?,
                matchday: row.get(2)?,
                date: row.get(3)?,
                competition: read(&row.get::<_, String>(4)?),
                team_id: row.get(5)?,
                opponent_team_id: row.get(6)?,
                home_team_id: row.get(7)?,
                away_team_id: row.get(8)?,
                goals_for: row.get(9)?,
                goals_against: row.get(10)?,
                possession_pct: row.get(11)?,
                shots: row.get(12)?,
                shots_on_target: row.get(13)?,
                passes_completed: row.get(14)?,
                passes_attempted: row.get(15)?,
                tackles_won: row.get(16)?,
                interceptions: row.get(17)?,
                fouls_committed: row.get(18)?,
                yellow_cards: row.get(19)?,
                red_cards: row.get(20)?,
            })
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    StatsState::from_records(player_matches, team_matches)
}

/// A player's record with a different value in every number.
fn player_record(
    fixture: &str,
    player: &str,
    team: &str,
    opponent: &str,
) -> PlayerMatchStatsRecord {
    PlayerMatchStatsRecord {
        fixture_id: fixture.into(),
        season: 2031,
        matchday: 17,
        date: "2032-01-09".into(),
        competition: FixtureCompetition::Cup,
        player_id: player.into(),
        team_id: team.into(),
        opponent_team_id: opponent.into(),
        home_team_id: "home".into(),
        away_team_id: "away".into(),
        home_goals: 3,
        away_goals: 2,
        minutes_played: 90,
        goals: 1,
        assists: 4,
        shots: 9,
        shots_on_target: 6,
        passes_completed: 41,
        passes_attempted: 52,
        tackles_won: 7,
        interceptions: 8,
        fouls_committed: 5,
        yellow_cards: 11,
        red_cards: 12,
        rating: 7.3,
    }
}

/// A club's record with a different value in every number, some too large for one byte.
fn team_record(fixture: &str, team: &str, opponent: &str, goals: [u8; 2]) -> TeamMatchStatsRecord {
    TeamMatchStatsRecord {
        fixture_id: fixture.into(),
        season: 2031,
        matchday: 17,
        date: "2032-01-09".into(),
        competition: FixtureCompetition::Cup,
        team_id: team.into(),
        opponent_team_id: opponent.into(),
        home_team_id: "home".into(),
        away_team_id: "away".into(),
        goals_for: goals[0],
        goals_against: goals[1],
        possession_pct: 61,
        shots: 301,
        shots_on_target: 302,
        passes_completed: 803,
        passes_attempted: 904,
        tackles_won: 305,
        interceptions: 306,
        fouls_committed: 307,
        yellow_cards: 13,
        red_cards: 14,
    }
}

/// One ordinary match, and rows no build should have written but the old tables allowed.
fn history_with_oddities() -> StatsState {
    let mut rescheduled = player_record("cup-final", "sub", "home", "away");
    rescheduled.date = "2032-02-20".into();
    rescheduled.away_goals = 0;
    let mut friendly = player_record("friendly", "striker", "home", "away");
    friendly.competition = FixtureCompetition::Friendly;
    StatsState::from_records(
        vec![
            player_record("cup-final", "striker", "home", "away"),
            player_record("cup-final", "keeper", "away", "home"),
            // Disagrees with the two above about the day and the score of the same fixture.
            rescheduled,
            // Of a club that is neither side of the match, against itself.
            player_record("cup-final", "guest", "elsewhere", "elsewhere"),
            // A match no club has a record of, saved before one that sorts ahead of it.
            friendly,
            player_record("a-first-by-name", "striker", "home", "away"),
        ],
        vec![
            team_record("cup-final", "away", "home", [2, 3]),
            team_record("cup-final", "home", "away", [3, 2]),
            team_record("cup-final", "elsewhere", "home", [4, 1]),
            // A match no player has a record of.
            team_record("walkover", "home", "away", [3, 0]),
        ],
    )
}

fn assert_same(found: &StatsState, expected: &StatsState) {
    assert_eq!(
        found.player_matches().collect::<Vec<_>>(),
        expected.player_matches().collect::<Vec<_>>()
    );
    assert_eq!(
        found.team_matches().collect::<Vec<_>>(),
        expected.team_matches().collect::<Vec<_>>()
    );
}

/// `matches` matches of 22 players each.
fn long_history(matches: usize) -> StatsState {
    let mut history = StatsState::default();
    for number in 0..matches {
        let fixture = format!("fixture-with-an-id-as-long-as-a-real-one-{number:06}");
        history.append(StatsState::from_records(
            (0..22)
                .map(|player| {
                    let (team, opponent) = [("home", "away"), ("away", "home")][player / 11];
                    let player = format!("player-with-an-id-as-long-as-a-real-one-{player:02}");
                    player_record(&fixture, &player, team, opponent)
                })
                .collect(),
            vec![
                team_record(&fixture, "home", "away", [3, 2]),
                team_record(&fixture, "away", "home", [2, 3]),
            ],
        ));
    }
    history
}

fn schema_version(path: &Path) -> i64 {
    Connection::open(path)
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

/// Given an older save with an ordinary match, and rows that contradict each other or their match
/// When this build opens it, and a second connection reads it
/// Then every record is as the old tables had it, in the order it was recorded.
#[test]
fn every_record_of_an_older_save_is_kept_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let history = history_with_oddities();
    let path = older_save(dir.path(), &history);
    assert_same(&spelled_out_rows(&path), &history);

    drop(GameDatabase::open_save(&path).expect("the older save opens"));

    let reader = Connection::open(&path).unwrap();
    // SQLite would otherwise happen to read each table in the order wanted, asked or not.
    reader
        .pragma_update(None, "reverse_unordered_selects", true)
        .unwrap();
    assert_same(&load_stats_state(&reader).unwrap(), &history);
}

/// Given the career v0.2.0 saved
/// When this build loads its statistics
/// Then they are the rows v0.2.0 wrote, in the same order.
#[test]
fn a_real_v020_saves_records_are_kept_in_order() {
    let id = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v0.2.0-save/saves");
    let dir = tempfile::tempdir().unwrap();
    for file in [format!("{id}.db"), "save_index.json".to_string()] {
        std::fs::copy(fixture.join(&file), dir.path().join(&file)).unwrap();
    }
    let saved = spelled_out_rows(&dir.path().join(format!("{id}.db")));
    assert_eq!(
        (saved.player_matches().len(), saved.team_matches().len()),
        (1659, 80)
    );

    let loaded = SaveManager::init(dir.path())
        .unwrap()
        .load_stats_state(id)
        .unwrap();

    assert_same(&loaded, &saved);
}

/// Given an older save this build has opened
/// When its history is loaded and saved again, and then once more with another match
/// Then nothing is written the first time, and every record is there after the second.
#[test]
fn saving_after_the_move_adds_to_the_records_it_moved() {
    let dir = tempfile::tempdir().unwrap();
    let path = older_save(dir.path(), &history_with_oddities());
    let save = GameDatabase::open_save(&path).unwrap();
    let mut history = load_stats_state(save.conn()).unwrap();

    let before = save.conn().total_changes();
    persist_stats_state(save.conn(), &history).unwrap();
    assert_eq!(save.conn().total_changes(), before);

    history.append(long_history(1));
    persist_stats_state(save.conn(), &history).unwrap();
    let reader = Connection::open(&path).unwrap();
    assert_same(&load_stats_state(&reader).unwrap(), &history);
}

/// Given an older save whose statistics are most of it
/// When this build opens it to load the career, and shrinks it
/// Then the file is less than half as large, and holds every record in order.
#[test]
fn an_older_save_takes_less_room_once_opened() {
    let dir = tempfile::tempdir().unwrap();
    let history = long_history(700);
    let path = older_save(dir.path(), &history);
    let size = |path: &Path| std::fs::metadata(path).unwrap().len();
    let before = size(&path);

    let save = GameDatabase::open_save(&path).unwrap();
    save.reclaim_free_space();

    assert_same(&load_stats_state(save.conn()).unwrap(), &history);
    drop(save);
    assert!(size(&path) * 2 < before, "{before} then {}", size(&path));
}

/// Given an older save and a disk that fills up while its statistics are moved
/// When the move fails
/// Then a second connection finds the save at its old version with every record, and it opens once
///      there is room.
#[test]
fn a_disk_that_fills_up_leaves_the_older_save_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let history = long_history(400);
    let path = older_save(dir.path(), &history);
    let mut conn = Connection::open(&path).unwrap();
    // No free pages left inside the file for the move to use.
    conn.execute_batch("VACUUM").unwrap();
    let pages: i64 = conn
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .unwrap();
    conn.pragma_update(None, "max_page_count", pages + 40)
        .unwrap();

    all_migrations()
        .to_latest(&mut conn)
        .expect_err("there is no room");
    drop(conn);

    assert_eq!(schema_version(&path), SPELLED_OUT as i64);
    assert_same(&spelled_out_rows(&path), &history);
    let save = GameDatabase::open_save(&path).expect("it opens with room again");
    assert_same(&load_stats_state(save.conn()).unwrap(), &history);
}

/// Given an older save whose move was cut short by a crash, half written and never committed
/// When it is opened again
/// Then it still had every record at its old version, and the move completes.
#[test]
fn a_crash_halfway_leaves_the_older_save_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let history = long_history(100);
    let path = older_save(dir.path(), &history);
    let journal = |path: &Path| PathBuf::from(format!("{}-journal", path.display()));
    let whole = std::fs::read(&path).unwrap();
    let crashed = dir.path().join("crashed.db");
    let conn = Connection::open(&path).unwrap();
    // A small cache makes SQLite write to the file before the commit.
    conn.execute_batch("PRAGMA cache_size = 10; BEGIN;")
        .unwrap();
    conn.execute_batch(COMPACT_SQL).unwrap();
    std::fs::copy(&path, &crashed).unwrap();
    std::fs::copy(journal(&path), journal(&crashed)).unwrap();
    drop(conn);
    assert_ne!(std::fs::read(&crashed).unwrap(), whole, "nothing written");
    assert_ne!(
        std::fs::read(journal(&crashed)).unwrap()[0],
        0,
        "nothing to roll back"
    );

    let found = spelled_out_rows(&crashed);

    assert_eq!(schema_version(&crashed), SPELLED_OUT as i64);
    assert_same(&found, &history);
    let save = GameDatabase::open_save(&crashed).expect("it opens again");
    assert_same(&load_stats_state(save.conn()).unwrap(), &history);
}
