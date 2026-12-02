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

use std::path::{Path, PathBuf};

use db::save_manager::SaveManager;
use domain::league::FixtureStatus;
use ofm_core::game::Game;

const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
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

/// Given the v0.2.0 career
/// When this build loads it as the game does
/// Then it is the career v0.2.0 saved: manager, club, date, world, squad and the played result.
#[test]
fn a_v020_career_loads_as_it_was_saved() {
    let saves = copied_saves();

    let game = load_as_the_game_does(saves.path());

    assert_the_career_v020_saved(&game);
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
