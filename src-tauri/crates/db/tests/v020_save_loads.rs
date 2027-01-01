//! A save from the last stable release loads in this build (#583, slice F).
//!
//! `tests/fixtures/v0.2.0-save/` is a career saved by v0.2.0's own code, written by
//! `scripts/generate-v020-save-fixture.sh` (see its `PROVENANCE.md`): a manager called Fixture
//! Manager at Paris Étoile, a month into the 2026 season, with the club's first league match
//! played. A player who updates from v0.2.0 opens exactly such a folder, so the tests open it the
//! way the game does: `SaveManager` lists it, `load_game` migrates and reads it (followed by the
//! two calls the `load_game` command makes), and a re-save is read back by a fresh `SaveManager`.
//!
//! The facts asserted are the ones v0.2.0 reported when it wrote the save (`facts.json`), so a
//! migration that loses or rewrites any of them fails here. The tracked fixture is never opened in
//! place: loading migrates the file, so each test works on a copy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use db::played_on_there::played_on_there;
use db::save_copy::{CopySource, copy_saves_into};
use db::save_index::{compute_checksum, load_index};
use db::save_manager::SaveManager;
use domain::league::FixtureStatus;
use ofm_core::game::Game;

const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
/// The last-played time the fixture's own index carries.
const V020_PLAYED_AT: &str = "2026-12-02T15:08:52.323992533+00:00";
/// A later play on the v0.2.0 career in the build that began with it.
const LATER: &str = "2099-03-01T18:00:00+00:00";
const SAVE_NAME: &str = "Fixture Career";
const MANAGER_NAME: &str = "Fixture Manager";
const CLUB_ID: &str = "3098121a-7bc5-49ab-9ae5-f9c3fc97757a";
const CLUB_NAME: &str = "Paris Étoile";
const DATE: &str = "2026-08-01";
const SQUAD_COUNT: usize = 22;
const TEAM_COUNT: usize = 16;
const PLAYER_COUNT: usize = 352;
/// v0.2.0's `MIGRATION_COUNT`: the schema version its saves carry.
const V020_SCHEMA_VERSION: i64 = 26;

/// The club's first league match, as v0.2.0 recorded it: matchday 1, away at f685…, won 0–3.
const PLAYED_FIXTURE_ID: &str = "19b14d86-d3f5-4e3c-9ab6-2180f974c481";
const PLAYED_HOME_ID: &str = "f685c7fa-fbac-4442-ad38-d3a4bbb8ec71";
const PLAYED_DATE: &str = "2026-07-31";

fn fixture_saves() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v0.2.0-save/saves")
}

/// A copy of the saves folder v0.2.0 left, in a temporary directory: loading migrates the file.
fn copied_saves() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a temp dir");
    for entry in std::fs::read_dir(fixture_saves()).expect("the fixture's saves folder") {
        let entry = entry.expect("an entry");
        std::fs::copy(entry.path(), dir.path().join(entry.file_name())).expect("a copied file");
    }
    dir
}

fn schema_version(db_path: &Path) -> i64 {
    rusqlite::Connection::open(db_path)
        .expect("the save opens")
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("a user_version")
}

/// Carry the career on in `dir` until `at`, updating its file and index as a save would.
fn play_on(dir: &Path, db_filename: &str, at: &str) {
    let db_path = dir.join(db_filename);
    let conn = rusqlite::Connection::open(&db_path).expect("the save opens");
    let changed = conn
        .execute("UPDATE game_meta SET last_played_at = ?1", [at])
        .expect("the play time is recorded");
    assert_eq!(changed, 1);
    drop(conn);
    let index_path = dir.join("save_index.json");
    let mut index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&index_path).expect("the index reads"))
            .expect("the index is JSON");
    let entry = index["saves"]
        .as_array_mut()
        .expect("the index lists saves")
        .iter_mut()
        .find(|entry| entry["db_filename"] == db_filename)
        .expect("the save is indexed");
    entry["last_played_at"] = at.into();
    entry["checksum"] = compute_checksum(&db_path).expect("the checksum").into();
    std::fs::write(&index_path, serde_json::to_string(&index).expect("JSON")).expect("write");
}

fn second_career_name(name: &str, channel: &str, played: &str) -> String {
    format!("{name} [{channel} {played}]")
}

fn copy_source(dir: &Path) -> CopySource<'_> {
    CopySource {
        saves_dir: dir,
        channel: "stable",
        name_second_career: second_career_name,
    }
}

/// What the `load_game` command does with a save: read it, then seed and refresh.
fn load_as_the_game_does(saves: &Path) -> Game {
    let mut manager = SaveManager::init(saves).expect("the saves folder opens");
    let mut game = manager.load_game(SAVE_ID).expect("the v0.2.0 save loads");
    manager.load_stats_state(SAVE_ID).expect("its stats load");
    ofm_core::ai_hiring::seed_ai_managers(&mut game);
    ofm_core::season_context::refresh_game_context(&mut game);
    game
}

/// Every fact v0.2.0 wrote about the career, read from `game`.
fn assert_the_career_v020_saved(game: &Game) {
    assert_eq!(game.manager.full_name(), MANAGER_NAME);
    assert_eq!(game.manager.team_id.as_deref(), Some(CLUB_ID));
    let club = game
        .teams
        .iter()
        .find(|team| team.id == CLUB_ID)
        .expect("the club is in the world");
    assert_eq!(club.name, CLUB_NAME);
    assert_eq!(game.clock.current_date.format("%Y-%m-%d").to_string(), DATE);
    assert_eq!(game.teams.len(), TEAM_COUNT);
    assert_eq!(game.players.len(), PLAYER_COUNT);
    let squad = game
        .players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(CLUB_ID))
        .count();
    assert_eq!(squad, SQUAD_COUNT);

    let played = game
        .competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .find(|fixture| fixture.id == PLAYED_FIXTURE_ID)
        .expect("the played match is in a competition");
    assert_eq!(played.status, FixtureStatus::Completed);
    assert_eq!(played.date, PLAYED_DATE);
    assert_eq!(played.home_team_id, PLAYED_HOME_ID);
    assert_eq!(played.away_team_id, CLUB_ID);
    let result = played
        .result
        .as_ref()
        .expect("the played match has its result");
    assert_eq!((result.home_goals, result.away_goals), (0, 3));
}

/// Given the saves folder a v0.2.0 player has
/// When this build opens it
/// Then the save is listed under its name and manager, and was written at v0.2.0's schema.
#[test]
fn a_v020_save_is_listed() {
    let saves = copied_saves();
    assert_eq!(
        schema_version(&saves.path().join(format!("{SAVE_ID}.db"))),
        V020_SCHEMA_VERSION
    );

    let listed = SaveManager::init(saves.path())
        .expect("the saves folder opens")
        .load_saves()
        .expect("the saves are listed");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, SAVE_ID);
    assert_eq!(listed[0].name, SAVE_NAME);
    assert_eq!(listed[0].manager_name, MANAGER_NAME);
}

/// Each row of a JSON `column` of `table`, by the id of whose it is, as the numbers in `fields`.
fn stored_numbers(
    saves: &Path,
    (table, column): (&str, &str),
    fields: [&str; 3],
) -> BTreeMap<String, Vec<[u64; 3]>> {
    let conn = rusqlite::Connection::open(saves.join(format!("{SAVE_ID}.db"))).expect("it opens");
    let mut statement = conn
        .prepare(&format!("SELECT id, {column} FROM {table}"))
        .expect("the table has the column");
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))
        .expect("the rows are read")
        .map(|row| {
            let (id, rows) = row.expect("a row");
            let rows: Vec<serde_json::Value> = serde_json::from_str(&rows).expect("JSON");
            let numbers = rows
                .iter()
                .map(|row| fields.map(|field| row[field].as_u64().expect("a number")))
                .collect();
            (id, numbers)
        })
        .collect()
}

/// Given a v0.2.0 save, whose world made up twelve past seasons for its clubs and players
/// When this build, which plays the last three, opens it
/// Then every one of those rows is as it was, the awards of all twelve are there, and no season counts
///      as played before the career
#[test]
fn a_v020_save_keeps_the_past_it_was_given() {
    let saves = copied_saves();
    let season = ["season", "appearances", "goals"];
    let careers = stored_numbers(saves.path(), ("players", "career"), season);
    let table_row = ["season", "league_position", "won"];
    let histories = stored_numbers(saves.path(), ("teams", "history"), table_row);
    assert!(careers.values().all(|rows| rows.len() == 12));
    assert!(histories.values().all(|rows| rows.len() == 12));

    let game = load_as_the_game_does(saves.path());

    let loaded_careers: BTreeMap<String, Vec<[u64; 3]>> = game
        .players
        .iter()
        .map(|player| {
            let rows = player.career.iter();
            let rows = rows.map(|row| [row.season, row.appearances, row.goals].map(u64::from));
            (player.id.clone(), rows.collect())
        })
        .collect();
    let loaded_histories: BTreeMap<String, Vec<[u64; 3]>> = game
        .teams
        .iter()
        .map(|team| {
            let rows = team.history.iter();
            let rows = rows.map(|row| [row.season, row.league_position, row.won].map(u64::from));
            (team.id.clone(), rows.collect())
        })
        .collect();
    assert_eq!(loaded_careers, careers);
    assert_eq!(loaded_histories, histories);
    assert_eq!(game.world_history.season_awards.len(), 12);
    assert_eq!(game.world_history.first_played_season, None);
}

/// Given the v0.2.0 career copied into this build, played on in the build that began with it,
///       and offered for copying again
/// When the copy, the second-career rule and the delete offer run
/// Then the copy migrates here while the source stays at v0.2.0's schema, the play there arrives
///      as a second career, and the delete offer names only the original copy here (#1617)
#[test]
fn a_v020_career_copies_and_becomes_a_second_career_after_play_there() {
    let stable = copied_saves();
    let nightly = tempfile::tempdir().expect("nightly saves");
    let db_filename = format!("{SAVE_ID}.db");
    let mut nightly_manager = SaveManager::init(nightly.path()).expect("nightly opens");

    let first = copy_saves_into(&mut nightly_manager, copy_source(stable.path()));

    assert_eq!(first.copied.len(), 1, "{first:?}");
    assert_eq!(first.copied[0].db_filename, db_filename);
    assert_eq!(first.copied[0].name, SAVE_NAME);
    assert!(first.copied_as_new.is_empty(), "{first:?}");
    assert_eq!(
        schema_version(&nightly.path().join(&db_filename)),
        db::migrations::MIGRATION_COUNT as i64,
        "the copy is migrated for this build"
    );
    assert_eq!(
        schema_version(&stable.path().join(&db_filename)),
        V020_SCHEMA_VERSION,
        "the v0.2.0 source is left as it was"
    );

    play_on(stable.path(), &db_filename, LATER);
    let again = copy_saves_into(&mut nightly_manager, copy_source(stable.path()));

    assert!(again.copied.is_empty(), "{again:?}");
    assert_eq!(again.copied_as_new.len(), 1, "{again:?}");
    let second_id = load_index(&nightly.path().join("save_index.json"))
        .expect("the nightly index reads")
        .expect("the nightly index exists")
        .saves
        .iter()
        .find(|entry| {
            entry.id != SAVE_ID && entry.name == second_career_name(SAVE_NAME, "stable", LATER)
        })
        .map(|entry| entry.id.clone())
        .expect("the second career is listed under its new name");
    assert_ne!(second_id, SAVE_ID);

    let here = load_index(&nightly.path().join("save_index.json"))
        .expect("the nightly index reads")
        .expect("the nightly index exists")
        .saves;
    let offered = played_on_there(&here, nightly.path(), stable.path());

    assert_eq!(offered.len(), 1, "{offered:?}");
    assert_eq!(offered[0].save_id, SAVE_ID);
    assert_eq!(offered[0].last_played_here, V020_PLAYED_AT);
    assert_eq!(offered[0].last_played_there, LATER);
    let stable_entries = load_index(&stable.path().join("save_index.json"))
        .expect("the stable index reads")
        .expect("the stable index exists")
        .saves;
    assert!(
        played_on_there(&stable_entries, stable.path(), nightly.path()).is_empty(),
        "the build that was played on has no stale copy to delete"
    );
}

/// Given the v0.2.0 career
/// When this build loads it as the game does
/// Then it is the career v0.2.0 saved: manager, club, date, world, squad and the played result.
#[test]
fn a_v020_career_loads_as_it_was_saved() {
    let saves = copied_saves();

    let game = load_as_the_game_does(saves.path());

    assert_the_career_v020_saved(&game);
}

/// Given the real v0.2.0 club budget, when the save upgrades and is saved again,
/// then both the season limit and available room match the original database.
#[test]
fn the_v020_transfer_budget_survives_upgrade_and_reload() {
    let saves = copied_saves();
    let original: i64 = rusqlite::Connection::open(saves.path().join(format!("{SAVE_ID}.db")))
        .unwrap()
        .query_row(
            "SELECT transfer_budget FROM teams WHERE id = ?1",
            [CLUB_ID],
            |row| row.get(0),
        )
        .unwrap();
    assert!(original > 0);
    let check = |game: &Game| {
        let club = game.teams.iter().find(|team| team.id == CLUB_ID).unwrap();
        assert_eq!(club.transfer_budget, original);
        assert_eq!(
            ofm_core::transfers::available_transfer_budget(game, club),
            original
        );
    };

    let mut manager = SaveManager::init(saves.path()).unwrap();
    let (game, stats) = manager.load_career(SAVE_ID).unwrap();
    check(&game);
    manager
        .save_game_with_stats(&game, &stats, SAVE_ID)
        .unwrap();
    drop(manager);

    check(&load_as_the_game_does(saves.path()));
}

/// Given the v0.2.0 career, loaded and saved again by this build
/// When a fresh SaveManager reads it back
/// Then nothing v0.2.0 wrote is lost, and the file is now at this build's schema.
#[test]
fn a_v020_career_survives_a_save_in_this_build() {
    let saves = copied_saves();
    let mut manager = SaveManager::init(saves.path()).expect("the saves folder opens");
    let game = manager.load_game(SAVE_ID).expect("the v0.2.0 save loads");
    let stats = manager.load_stats_state(SAVE_ID).expect("its stats load");

    manager
        .save_game_with_stats(&game, &stats, SAVE_ID)
        .expect("this build saves it");
    drop(manager);

    let reread = load_as_the_game_does(saves.path());
    assert_the_career_v020_saved(&reread);
    assert_eq!(
        schema_version(&saves.path().join(format!("{SAVE_ID}.db"))),
        db::migrations::MIGRATION_COUNT as i64
    );
}

/// Move the career's first day a year back, so the loaded career is over a year old while its
/// journal still starts at the load.
fn age_the_career_a_year(dir: &Path) {
    let conn = rusqlite::Connection::open(dir.join(format!("{SAVE_ID}.db"))).expect("the save");
    let changed = conn
        .execute(
            "UPDATE game_meta SET start_date = '2025' || substr(start_date, 5)",
            [],
        )
        .expect("the career start moves back");
    assert_eq!(changed, 1);
    drop(conn);
    // The index carries the file's checksum.
    play_on(dir, &format!("{SAVE_ID}.db"), V020_PLAYED_AT);
}

/// Given a v0.2.0 career over a year old, whose journal cannot hold the gates and sponsor money it
///       earned before this build loaded it, with a wage budget far above its income
/// When the season is played out and rolls over
/// Then the player's budget is not cut: the journal does not yet hold a year to judge it by
#[test]
fn an_old_careers_first_rollover_does_not_cut_on_a_journal_it_does_not_have() {
    let saves = copied_saves();
    age_the_career_a_year(saves.path());
    let mut game = load_as_the_game_does(saves.path());
    assert_eq!(game.board.income_history_from.as_deref(), Some(DATE));
    let budget = |game: &Game| {
        game.teams
            .iter()
            .find(|team| team.id == CLUB_ID)
            .expect("the club")
            .wage_budget
    };
    game.teams
        .iter_mut()
        .find(|team| team.id == CLUB_ID)
        .expect("the club")
        .wage_budget = 5_000_000;

    for _ in 0..600 {
        if ofm_core::end_of_season::is_season_complete(&game) {
            break;
        }
        ofm_core::turn::process_day(&mut game);
    }
    assert!(ofm_core::end_of_season::is_season_complete(&game));
    assert_eq!(
        game.manager.team_id.as_deref(),
        Some(CLUB_ID),
        "still in post"
    );
    ofm_core::end_of_season::process_end_of_season(&mut game);

    assert_eq!(budget(&game), 5_000_000);
    assert!(
        !game
            .messages
            .iter()
            .any(|message| message.id.starts_with("wage_budget_trim_"))
    );
}
