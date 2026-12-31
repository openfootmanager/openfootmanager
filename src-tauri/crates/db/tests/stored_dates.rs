use db::game_database::GameDatabase;
use db::game_persistence::{GamePersistenceReader, GamePersistenceWriter};
use db::save_manager::SaveManager;
use domain::league::{FixtureStatus, MatchResult};
use domain::manager::Manager;
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::{inbox_archive, save_notice, schedule, turn};
use serde_json::{Value, json};

const OFFSET: &str = "2026-07-01T00:00:00+00:00";
const ZULU: &str = "2026-07-01T00:00:00Z";

fn career() -> Game {
    let manager = Manager::new(
        "m".into(),
        "Pat".into(),
        "Hill".into(),
        "1980-02-03".into(),
        "ENG".into(),
    );
    let mut clock = GameClock::new("2026-06-30T00:00:00Z".parse().unwrap());
    clock.advance_days(1);
    let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
    game.seed = 17;
    game
}

fn matchday() -> Game {
    let mut game = career();
    let mut league = schedule::generate_league(
        "League",
        2026,
        &["a".into(), "b".into()],
        game.clock.get_date(),
    );
    league.fixtures[0].status = FixtureStatus::Completed;
    league.fixtures[0].result = Some(MatchResult::default());
    game.league = Some(league);
    turn::generate_matchday_news(&mut game, "2026-07-01");
    save_notice::announce_set_aside_data(&mut game, 1);
    game
}

fn write(game: &Game) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let db = GameDatabase::open(&dir.path().join("career.db")).unwrap();
    GamePersistenceWriter::write_game(&db, game, "career", "Career").unwrap();
    dir
}

/// Given yesterday's start and today's game date in either UTC spelling, when a fresh
/// reader loads the career, then the two distinct days survive and the clock emits Z.
#[test]
fn either_stored_utc_suffix_loads_to_the_same_clock_json() {
    for suffix in ["+00:00", "Z"] {
        let dir = write(&career());
        let path = dir.path().join("career.db");
        let rows = rusqlite::Connection::open(&path)
            .unwrap()
            .execute(
                "UPDATE game_meta SET start_date = ?1, game_date = ?2",
                [
                    format!("2026-06-30T00:00:00{suffix}"),
                    format!("2026-07-01T00:00:00{suffix}"),
                ],
            )
            .unwrap();
        assert_eq!(rows, 1);
        let loaded = GamePersistenceReader::read_game(&GameDatabase::open(&path).unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(&loaded.clock).unwrap(),
            json!({
                "start_date":"2026-06-30T00:00:00Z", "current_date":ZULU
            }),
            "{suffix}"
        );
    }
}

/// Given news and mail generated from the clock, when saved, then every row
/// has an explicit UTC offset before any load can alter it.
#[test]
fn matchday_articles_and_inbox_notices_store_the_numeric_utc_offset() {
    let dir = write(&matchday());
    let conn = rusqlite::Connection::open(dir.path().join("career.db")).unwrap();
    for (query, count) in [
        ("SELECT date FROM news", 2),
        ("SELECT date FROM messages", 1),
    ] {
        let dates = conn
            .prepare(query)
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(dates, vec![OFFSET; count], "{query}");
    }
}

/// Given simultaneous records whose ids favour the offset spelling, when read newest
/// first, then the text ending in Z still comes first, including across an archive cursor.
#[test]
fn news_and_mail_sort_by_stored_text_even_when_two_instants_are_equal() {
    let mut game = matchday();
    game.news[0].id = "z".into();
    game.news[1].id = "a".into();
    game.news[1].date = ZULU.into();
    game.messages[0].id = "z".into();
    let mut other = game.messages[0].clone();
    other.id = "a".into();
    other.date = ZULU.into();
    game.messages.push(other);
    game.archived_messages = game.messages.clone();
    let dir = write(&game);
    let db = GameDatabase::open(&dir.path().join("career.db")).unwrap();
    let loaded = GamePersistenceReader::read_game(&db).unwrap();
    assert_eq!(
        loaded
            .news
            .iter()
            .map(|a| a.date.as_str())
            .collect::<Vec<_>>(),
        [ZULU, OFFSET]
    );
    for mailbox in [&loaded.messages, &loaded.archived_messages] {
        assert_eq!(
            mailbox.iter().map(|m| m.date.as_str()).collect::<Vec<_>>(),
            [ZULU, OFFSET]
        );
    }
    let first = inbox_archive::page(&loaded, None, 1);
    assert_eq!(first.items[0].date, ZULU);
    let cursor = first.next_before.unwrap();
    let second = inbox_archive::page(&loaded, Some(&cursor), 1);
    assert_eq!(second.items[0].date, OFFSET);
}

fn assert_wall_time(text: &str) {
    let time = text
        .strip_suffix("+00:00")
        .unwrap_or_else(|| panic!("{text}"))
        .replace(|c: char| c.is_ascii_digit(), "0");
    let fraction = time
        .strip_prefix("0000-00-00T00:00:00")
        .unwrap_or_else(|| panic!("{text}"));
    assert!(
        matches!(fraction, "" | ".000" | ".000000" | ".000000000"),
        "{text}"
    );
}

/// Given a newly created save, when its index and metadata are written and updated,
/// then both timestamp pairs have a numeric UTC offset and optional fractional seconds.
#[test]
fn save_index_and_database_wall_times_keep_their_offset() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let game = career();
    let id = saves.create_save(&game, "Career").unwrap();
    for overwrite in [false, true] {
        if overwrite {
            saves.save_game(&game, &id).unwrap();
        }
        let index: Value =
            serde_json::from_slice(&std::fs::read(dir.path().join("save_index.json")).unwrap())
                .unwrap();
        let conn = rusqlite::Connection::open(saves.save_db_path(&id).unwrap()).unwrap();
        let times: [String; 2] = conn
            .query_row(
                "SELECT created_at,last_played_at FROM game_meta",
                [],
                |row| Ok([row.get(0)?, row.get(1)?]),
            )
            .unwrap();
        for (field, time) in ["created_at", "last_played_at"].into_iter().zip(times) {
            assert_wall_time(index["saves"][0][field].as_str().unwrap());
            assert_wall_time(&time);
        }
    }
}

/// Given snapshotting is on, when a save is overwritten, then its sibling is dated to milliseconds.
#[cfg(feature = "save-snapshots")]
#[test]
fn the_snapshot_name_includes_a_compact_date_and_milliseconds() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let game = career();
    let id = saves.create_save(&game, "Career").unwrap();
    saves.save_game(&game, &id).unwrap();
    let prefix = format!("{id}.db.snap-");
    let stamp = std::fs::read_dir(dir.path())
        .unwrap()
        .find_map(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_str()
                .unwrap()
                .strip_prefix(&prefix)
                .map(str::to_owned)
        })
        .expect("snapshot");
    assert_eq!(
        stamp.replace(|c: char| c.is_ascii_digit(), "0"),
        "00000000-000000.000"
    );
}

/// Given a manager profile in a private folder, when created and used,
/// then both timestamps on disk have the same shape as the save index.
#[test]
fn profile_creation_and_last_use_store_the_wall_time_with_a_numeric_offset() {
    use db::manager_profile::{add_profile, touch_profile};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let profile = add_profile(
        &path,
        "Pat".into(),
        "Hill".into(),
        "1980-02-03".into(),
        "ENG".into(),
    )
    .unwrap();
    assert!(touch_profile(&path, &profile.id).unwrap());
    let index: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for field in ["created_at", "last_used_at"] {
        assert_wall_time(index["profiles"][0][field].as_str().unwrap());
    }
}
