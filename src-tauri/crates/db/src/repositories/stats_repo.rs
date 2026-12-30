use std::collections::HashMap;

use domain::stats::{PlayerMatchStatsRecord, StatsState, TeamMatchStatsRecord};
use rusqlite::{Connection, OptionalExtension, params};

use super::fixture_competition::parse_fixture_competition;
use crate::stored_enum::StoredEnum;

const GAME_PERSISTENCE_LOAD_ERROR: &str = "be.error.gamePersistence.loadFailed";
const GAME_PERSISTENCE_WRITE_ERROR: &str = "be.error.gamePersistence.writeFailed";

fn write_failed(_: rusqlite::Error) -> String {
    GAME_PERSISTENCE_WRITE_ERROR.to_string()
}

/// What a row says about its match. The file keeps each once, and the rows point at it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MatchFacts<'a> {
    fixture_id: &'a str,
    season: u32,
    matchday: u32,
    date: &'a str,
    competition: &'static str,
    home_team_id: &'a str,
    away_team_id: &'a str,
    home_goals: u8,
    away_goals: u8,
}

impl<'a> MatchFacts<'a> {
    fn of_player(record: &'a PlayerMatchStatsRecord) -> Self {
        Self {
            fixture_id: &record.fixture_id,
            season: record.season,
            matchday: record.matchday,
            date: &record.date,
            competition: record.competition.stored(),
            home_team_id: &record.home_team_id,
            away_team_id: &record.away_team_id,
            home_goals: record.home_goals,
            away_goals: record.away_goals,
        }
    }

    /// A team's record gives the score from its own side.
    fn of_team(record: &'a TeamMatchStatsRecord) -> Self {
        let (home_goals, away_goals) = if record.team_id == record.away_team_id {
            (record.goals_against, record.goals_for)
        } else {
            (record.goals_for, record.goals_against)
        };
        Self {
            fixture_id: &record.fixture_id,
            season: record.season,
            matchday: record.matchday,
            date: &record.date,
            competition: record.competition.stored(),
            home_team_id: &record.home_team_id,
            away_team_id: &record.away_team_id,
            home_goals,
            away_goals,
        }
    }
}

/// Appends records to the file, adding the ids and matches they are the first to name.
struct RecordWriter<'a> {
    conn: &'a Connection,
    ids: HashMap<&'a str, i64>,
    matches: HashMap<MatchFacts<'a>, i64>,
}

impl<'a> RecordWriter<'a> {
    fn new(conn: &'a Connection) -> Self {
        Self {
            conn,
            ids: HashMap::new(),
            matches: HashMap::new(),
        }
    }

    /// The number the file gives the player or club `text_id`.
    fn number_of(&mut self, text_id: &'a str) -> rusqlite::Result<i64> {
        if let Some(number) = self.ids.get(text_id) {
            return Ok(*number);
        }
        let held = self
            .conn
            .prepare_cached("SELECT id FROM match_stat_ids WHERE text_id = ?1")?
            .query_row([text_id], |row| row.get(0))
            .optional()?;
        let number = match held {
            Some(number) => number,
            None => self
                .conn
                .prepare_cached("INSERT INTO match_stat_ids (text_id) VALUES (?1)")?
                .insert([text_id])?,
        };
        self.ids.insert(text_id, number);
        Ok(number)
    }

    /// The number of the match with these facts. One the file holds already is found, not written
    /// again, so the same record twice still breaks the table's unique key.
    fn match_number(&mut self, facts: MatchFacts<'a>) -> rusqlite::Result<i64> {
        if let Some(number) = self.matches.get(&facts) {
            return Ok(*number);
        }
        let home = self.number_of(facts.home_team_id)?;
        let away = self.number_of(facts.away_team_id)?;
        let values = params![
            facts.fixture_id,
            facts.season,
            facts.matchday,
            facts.date,
            facts.competition,
            home,
            away,
            facts.home_goals,
            facts.away_goals,
        ];
        let held = self
            .conn
            .prepare_cached(
                "SELECT id FROM match_stat_matches
                 WHERE fixture_id = ?1 AND season = ?2 AND matchday = ?3 AND date = ?4
                   AND competition = ?5 AND home_team = ?6 AND away_team = ?7
                   AND home_goals = ?8 AND away_goals = ?9",
            )?
            .query_row(values, |row| row.get(0))
            .optional()?;
        let number = match held {
            Some(number) => number,
            None => self
                .conn
                .prepare_cached(
                    "INSERT INTO match_stat_matches (
                        fixture_id, season, matchday, date, competition, home_team, away_team,
                        home_goals, away_goals
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )?
                .insert(values)?,
        };
        self.matches.insert(facts, number);
        Ok(number)
    }

    fn append_players(&mut self, records: &'a [PlayerMatchStatsRecord]) -> rusqlite::Result<()> {
        let conn = self.conn;
        let mut insert = conn.prepare(
            "INSERT INTO match_stat_players (
                match_id, player, team, opponent,
                minutes_played, goals, assists, shots, shots_on_target, passes_completed,
                passes_attempted, tackles_won, interceptions, fouls_committed, yellow_cards,
                red_cards, rating
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        )?;
        for record in records {
            insert.execute(params![
                self.match_number(MatchFacts::of_player(record))?,
                self.number_of(&record.player_id)?,
                self.number_of(&record.team_id)?,
                self.number_of(&record.opponent_team_id)?,
                record.minutes_played,
                record.goals,
                record.assists,
                record.shots,
                record.shots_on_target,
                record.passes_completed,
                record.passes_attempted,
                record.tackles_won,
                record.interceptions,
                record.fouls_committed,
                record.yellow_cards,
                record.red_cards,
                record.rating,
            ])?;
        }
        Ok(())
    }

    fn append_teams(&mut self, records: &'a [TeamMatchStatsRecord]) -> rusqlite::Result<()> {
        let conn = self.conn;
        let mut insert = conn.prepare(
            "INSERT INTO match_stat_teams (
                match_id, team, opponent,
                goals_for, goals_against, possession_pct, shots, shots_on_target,
                passes_completed, passes_attempted, tackles_won, interceptions,
                fouls_committed, yellow_cards, red_cards
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        )?;
        for record in records {
            insert.execute(params![
                self.match_number(MatchFacts::of_team(record))?,
                self.number_of(&record.team_id)?,
                self.number_of(&record.opponent_team_id)?,
                record.goals_for,
                record.goals_against,
                record.possession_pct,
                record.shots,
                record.shots_on_target,
                record.passes_completed,
                record.passes_attempted,
                record.tackles_won,
                record.interceptions,
                record.fouls_committed,
                record.yellow_cards,
                record.red_cards,
            ])?;
        }
        Ok(())
    }
}

fn append_records(
    conn: &Connection,
    players: &[PlayerMatchStatsRecord],
    teams: &[TeamMatchStatsRecord],
) -> Result<(), String> {
    let mut writer = RecordWriter::new(conn);
    writer.append_players(players).map_err(write_failed)?;
    writer.append_teams(teams).map_err(write_failed)
}

pub fn replace_stats_state(conn: &Connection, stats: &StatsState) -> Result<(), String> {
    conn.execute_batch(
        "DELETE FROM match_stat_players;
         DELETE FROM match_stat_teams;
         DELETE FROM match_stat_matches;
         DELETE FROM match_stat_ids;",
    )
    .map_err(write_failed)?;
    append_records(conn, &stats.player_matches, &stats.team_matches)
}

/// Writes the match records the file does not hold yet.
///
/// The history only ever grows by appending, and rows are written in order, so the file's newest
/// row (`MAX(id)`) says how many records it already holds: those are skipped and only the tail
/// is inserted. Before trusting that, the newest row must be the record it should be; a file that
/// holds more than memory, or a different history, is rewritten in full instead of appended to.
pub fn persist_stats_state(conn: &Connection, stats: &StatsState) -> Result<(), String> {
    let players_held = held_prefix(
        conn,
        "match_stat_players",
        "player",
        &stats.player_matches,
        |r| (r.fixture_id.as_str(), r.player_id.as_str()),
    )?;
    let teams_held = held_prefix(conn, "match_stat_teams", "team", &stats.team_matches, |r| {
        (r.fixture_id.as_str(), r.team_id.as_str())
    })?;
    match (players_held, teams_held) {
        (Some(players), Some(teams)) => append_records(
            conn,
            &stats.player_matches[players..],
            &stats.team_matches[teams..],
        ),
        _ => replace_stats_state(conn, stats),
    }
}

/// How many of `records` the table already holds, or `None` when the table is not a prefix of them.
///
/// The prefix is judged by its newest row alone: the table's `MAX(id)` is taken as the number of
/// rows it holds (a rewrite empties the table first, so the ids are contiguous from 1) and that row
/// must be the record at the same place in memory. That is enough because
/// saves are the only writer and only ever append, and the load reads the table in `id` order, so
/// memory keeps the order the file has. A file altered in the middle by something else would not be
/// noticed here.
fn held_prefix<T>(
    conn: &Connection,
    table: &str,
    subject_column: &str,
    records: &[T],
    key: impl Fn(&T) -> (&str, &str),
) -> Result<Option<usize>, String> {
    let newest: Option<i64> = conn
        .query_row(&format!("SELECT MAX(id) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(write_failed)?;
    let Some(held) = newest else {
        return Ok(Some(0));
    };
    let held = usize::try_from(held).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let Some(last_held) = held.checked_sub(1).and_then(|index| records.get(index)) else {
        return Ok(None);
    };
    let stored: Option<(String, String)> = conn
        .query_row(
            &format!(
                "SELECT played.fixture_id, subject.text_id
                 FROM {table} AS record
                 JOIN match_stat_matches AS played ON played.id = record.match_id
                 JOIN match_stat_ids AS subject ON subject.id = record.{subject_column}
                 WHERE record.id = ?1"
            ),
            [held as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(write_failed)?;
    let (fixture, subject) = key(last_held);
    Ok(
        (stored.as_ref().map(|(f, s)| (f.as_str(), s.as_str())) == Some((fixture, subject)))
            .then_some(held),
    )
}

/// The ids and matches a file's rows point at, by the number it gives each.
struct Numbered {
    ids: HashMap<i64, String>,
    matches: HashMap<i64, StoredMatch>,
}

struct StoredMatch {
    fixture_id: String,
    season: u32,
    matchday: u32,
    date: String,
    competition: String,
    home_team: i64,
    away_team: i64,
    home_goals: u8,
    away_goals: u8,
}

/// A row that points at nothing is a broken file, and fails the load.
fn pointed_at<T>(numbered: &HashMap<i64, T>, number: i64) -> rusqlite::Result<&T> {
    numbered
        .get(&number)
        .ok_or(rusqlite::Error::QueryReturnedNoRows)
}

impl Numbered {
    fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let ids = conn
            .prepare("SELECT id, text_id FROM match_stat_ids")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let matches = conn
            .prepare(
                "SELECT id, fixture_id, season, matchday, date, competition, home_team, away_team,
                        home_goals, away_goals
                 FROM match_stat_matches",
            )?
            .query_map([], |row| {
                let stored = StoredMatch {
                    fixture_id: row.get(1)?,
                    season: row.get(2)?,
                    matchday: row.get(3)?,
                    date: row.get(4)?,
                    competition: row.get(5)?,
                    home_team: row.get(6)?,
                    away_team: row.get(7)?,
                    home_goals: row.get(8)?,
                    away_goals: row.get(9)?,
                };
                Ok((row.get(0)?, stored))
            })?
            .collect::<Result<_, _>>()?;
        Ok(Self { ids, matches })
    }

    fn id(&self, number: i64) -> rusqlite::Result<String> {
        pointed_at(&self.ids, number).cloned()
    }
}

fn load_players(
    conn: &Connection,
    numbered: &Numbered,
) -> rusqlite::Result<Vec<PlayerMatchStatsRecord>> {
    conn.prepare(
        "SELECT match_id, player, team, opponent,
                minutes_played, goals, assists, shots, shots_on_target, passes_completed,
                passes_attempted, tackles_won, interceptions, fouls_committed, yellow_cards,
                red_cards, rating
         FROM match_stat_players
         ORDER BY id",
    )?
    .query_map([], |row| {
        let played = pointed_at(&numbered.matches, row.get(0)?)?;
        Ok(PlayerMatchStatsRecord {
            fixture_id: played.fixture_id.clone(),
            season: played.season,
            matchday: played.matchday,
            date: played.date.clone(),
            competition: parse_fixture_competition(&played.competition),
            player_id: numbered.id(row.get(1)?)?,
            team_id: numbered.id(row.get(2)?)?,
            opponent_team_id: numbered.id(row.get(3)?)?,
            home_team_id: numbered.id(played.home_team)?,
            away_team_id: numbered.id(played.away_team)?,
            home_goals: played.home_goals,
            away_goals: played.away_goals,
            minutes_played: row.get(4)?,
            goals: row.get(5)?,
            assists: row.get(6)?,
            shots: row.get(7)?,
            shots_on_target: row.get(8)?,
            passes_completed: row.get(9)?,
            passes_attempted: row.get(10)?,
            tackles_won: row.get(11)?,
            interceptions: row.get(12)?,
            fouls_committed: row.get(13)?,
            yellow_cards: row.get(14)?,
            red_cards: row.get(15)?,
            rating: row.get(16)?,
        })
    })?
    .collect()
}

fn load_teams(
    conn: &Connection,
    numbered: &Numbered,
) -> rusqlite::Result<Vec<TeamMatchStatsRecord>> {
    conn.prepare(
        "SELECT match_id, team, opponent,
                goals_for, goals_against, possession_pct, shots, shots_on_target,
                passes_completed, passes_attempted, tackles_won, interceptions,
                fouls_committed, yellow_cards, red_cards
         FROM match_stat_teams
         ORDER BY id",
    )?
    .query_map([], |row| {
        let played = pointed_at(&numbered.matches, row.get(0)?)?;
        Ok(TeamMatchStatsRecord {
            fixture_id: played.fixture_id.clone(),
            season: played.season,
            matchday: played.matchday,
            date: played.date.clone(),
            competition: parse_fixture_competition(&played.competition),
            team_id: numbered.id(row.get(1)?)?,
            opponent_team_id: numbered.id(row.get(2)?)?,
            home_team_id: numbered.id(played.home_team)?,
            away_team_id: numbered.id(played.away_team)?,
            goals_for: row.get(3)?,
            goals_against: row.get(4)?,
            possession_pct: row.get(5)?,
            shots: row.get(6)?,
            shots_on_target: row.get(7)?,
            passes_completed: row.get(8)?,
            passes_attempted: row.get(9)?,
            tackles_won: row.get(10)?,
            interceptions: row.get(11)?,
            fouls_committed: row.get(12)?,
            yellow_cards: row.get(13)?,
            red_cards: row.get(14)?,
        })
    })?
    .collect()
}

pub fn load_stats_state(conn: &Connection) -> Result<StatsState, String> {
    read_history(conn, || {}).map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())
}

/// The whole history as one committed state. The rows are numbers that mean something only beside
/// the ids and matches read before them, and another window or an MCP agent can save the same file
/// in between: without the transaction a new row could point at a match not read, or, after a
/// rewrite, at another one.
///
/// `once_numbered` runs between the two reads, where a test makes that other save.
fn read_history(conn: &Connection, once_numbered: impl FnOnce()) -> rusqlite::Result<StatsState> {
    let read = conn.unchecked_transaction()?;
    let numbered = Numbered::load(&read)?;
    once_numbered();
    let history = StatsState {
        player_matches: load_players(&read, &numbered)?,
        team_matches: load_teams(&read, &numbered)?,
    };
    read.commit()?;
    Ok(history)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_database::GameDatabase;
    use domain::league::FixtureCompetition;
    use rusqlite::Connection;

    fn test_db() -> GameDatabase {
        GameDatabase::open_in_memory().unwrap()
    }

    fn sample_stats_state() -> StatsState {
        StatsState {
            player_matches: vec![PlayerMatchStatsRecord {
                fixture_id: "fixture-001".to_string(),
                season: 2025,
                matchday: 1,
                date: "2025-08-10".to_string(),
                competition: FixtureCompetition::League,
                player_id: "player-001".to_string(),
                team_id: "team-001".to_string(),
                opponent_team_id: "team-002".to_string(),
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                home_goals: 2,
                away_goals: 1,
                minutes_played: 90,
                goals: 1,
                assists: 0,
                shots: 3,
                shots_on_target: 2,
                passes_completed: 18,
                passes_attempted: 22,
                tackles_won: 1,
                interceptions: 0,
                fouls_committed: 1,
                yellow_cards: 0,
                red_cards: 0,
                rating: 7.4,
            }],
            team_matches: vec![TeamMatchStatsRecord {
                fixture_id: "fixture-001".to_string(),
                season: 2025,
                matchday: 1,
                date: "2025-08-10".to_string(),
                competition: FixtureCompetition::League,
                team_id: "team-001".to_string(),
                opponent_team_id: "team-002".to_string(),
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                goals_for: 2,
                goals_against: 1,
                possession_pct: 54,
                shots: 12,
                shots_on_target: 5,
                passes_completed: 310,
                passes_attempted: 360,
                tackles_won: 14,
                interceptions: 8,
                fouls_committed: 10,
                yellow_cards: 1,
                red_cards: 0,
            }],
        }
    }

    #[test]
    fn test_replace_stats_state_roundtrip() {
        let db = test_db();
        let stats = sample_stats_state();

        replace_stats_state(db.conn(), &stats).unwrap();
        let loaded = load_stats_state(db.conn()).unwrap();

        assert_eq!(loaded.player_matches, stats.player_matches);
        assert_eq!(loaded.team_matches, stats.team_matches);
    }

    fn player_row(fixture: &str, player: &str) -> PlayerMatchStatsRecord {
        PlayerMatchStatsRecord {
            fixture_id: fixture.to_string(),
            player_id: player.to_string(),
            ..sample_stats_state().player_matches[0].clone()
        }
    }

    fn team_row(fixture: &str, team: &str) -> TeamMatchStatsRecord {
        TeamMatchStatsRecord {
            fixture_id: fixture.to_string(),
            team_id: team.to_string(),
            ..sample_stats_state().team_matches[0].clone()
        }
    }

    /// The away club's record of the match `team_row` gives the home club's of.
    fn away_row(fixture: &str) -> TeamMatchStatsRecord {
        TeamMatchStatsRecord {
            opponent_team_id: "team-001".to_string(),
            goals_for: 1,
            goals_against: 2,
            ..team_row(fixture, "team-002")
        }
    }

    /// One played match: 22 players and the two teams, the same in every match.
    fn a_match(fixture: &str) -> StatsState {
        StatsState {
            player_matches: (0..22)
                .map(|n| player_row(fixture, &format!("p{n}")))
                .collect(),
            team_matches: vec![team_row(fixture, "team-001"), away_row(fixture)],
        }
    }

    fn history_of(matches: usize) -> StatsState {
        let mut stats = StatsState::default();
        for n in 0..matches {
            stats.append(a_match(&format!("fixture-{n:04}")));
        }
        stats
    }

    /// The records of two states, whatever order a load returns them in.
    fn assert_same_records(left: &StatsState, right: &StatsState) {
        let players = |s: &StatsState| {
            let mut keys: Vec<_> = s
                .player_matches
                .iter()
                .map(|r| (r.fixture_id.clone(), r.player_id.clone()))
                .collect();
            keys.sort();
            keys
        };
        let teams = |s: &StatsState| {
            let mut keys: Vec<_> = s
                .team_matches
                .iter()
                .map(|r| (r.fixture_id.clone(), r.team_id.clone()))
                .collect();
            keys.sort();
            keys
        };
        assert_eq!(players(left), players(right));
        assert_eq!(teams(left), teams(right));
    }

    fn rows_written_by(conn: &Connection, save: impl FnOnce()) -> u64 {
        let before = conn.total_changes();
        save();
        conn.total_changes() - before
    }

    /// Given a history already saved, when the same history is saved again,
    /// then nothing is written.
    #[test]
    fn saving_an_unchanged_history_writes_nothing() {
        let db = test_db();
        let stats = history_of(40);
        persist_stats_state(db.conn(), &stats).unwrap();

        let written = rows_written_by(db.conn(), || {
            persist_stats_state(db.conn(), &stats).unwrap();
        });

        assert_eq!(written, 0);
    }

    /// Given a saved history and one more match played, when it is saved, then only that
    /// match, its 22 player rows and its 2 team rows are written, however long the history is.
    #[test]
    fn saving_one_more_match_writes_only_that_match() {
        let db = test_db();
        let mut stats = history_of(60);
        persist_stats_state(db.conn(), &stats).unwrap();
        stats.append(a_match("fixture-new"));

        let written = rows_written_by(db.conn(), || {
            persist_stats_state(db.conn(), &stats).unwrap();
        });

        assert_eq!(written, 25);
        assert_same_records(&load_stats_state(db.conn()).unwrap(), &stats);
    }

    /// Given a history saved, loaded, extended and saved again, when the file is read through a
    /// second connection, then every record is there exactly once.
    #[test]
    fn nothing_is_lost_or_duplicated_across_save_reload_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save.db");
        let writer = GameDatabase::open(&path).unwrap();
        persist_stats_state(writer.conn(), &history_of(10)).unwrap();

        let mut reloaded = load_stats_state(writer.conn()).unwrap();
        reloaded.append(a_match("fixture-after-reload"));
        persist_stats_state(writer.conn(), &reloaded).unwrap();
        persist_stats_state(writer.conn(), &reloaded).unwrap();

        let reader = Connection::open(&path).unwrap();
        let count = |sql: &str| {
            reader
                .query_row(sql, [], |row| row.get::<_, i64>(0))
                .unwrap()
        };
        let rows_and_distinct = |table: &str, subject: &str| {
            (
                count(&format!("SELECT COUNT(*) FROM {table}")),
                count(&format!(
                    "SELECT COUNT(*) FROM (SELECT DISTINCT match_id, {subject} FROM {table})"
                )),
            )
        };
        assert_eq!(
            rows_and_distinct("match_stat_players", "player"),
            (242, 242)
        );
        assert_eq!(rows_and_distinct("match_stat_teams", "team"), (22, 22));
        assert_eq!(count("SELECT COUNT(*) FROM match_stat_matches"), 11);
        assert_eq!(count("SELECT COUNT(*) FROM match_stat_ids"), 22 + 2);
    }

    /// Loads the history of `path` while a second connection tries to make `other_save` after the
    /// ids and matches are read and before the rows are.
    fn load_during(path: &std::path::Path, other_save: impl FnOnce(&Connection)) -> StatsState {
        let reader = Connection::open(path).unwrap();
        let writer = Connection::open(path).unwrap();
        writer.busy_timeout(std::time::Duration::ZERO).unwrap();
        read_history(&reader, || {
            let transaction = writer.unchecked_transaction().unwrap();
            other_save(&transaction);
            // Refused while the load holds the file, which is one way for the load to be whole.
            if let Err(error) = transaction.commit() {
                assert_eq!(
                    error.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy),
                    "{error}"
                );
            }
        })
        .expect("a healthy save loads")
    }

    /// Given a saved history being loaded
    /// When another connection saves one more match in the middle of the load
    /// Then the load succeeds with the history as it was: no row points at a match it did not read.
    #[test]
    fn a_match_saved_during_a_load_does_not_break_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save.db");
        let history = history_of(3);
        persist_stats_state(GameDatabase::open(&path).unwrap().conn(), &history).unwrap();
        let mut longer = history.clone();
        longer.append(a_match("fixture-during-the-load"));

        let loaded = load_during(&path, |conn| persist_stats_state(conn, &longer).unwrap());

        assert_eq!(loaded.player_matches, history.player_matches);
        assert_eq!(loaded.team_matches, history.team_matches);
    }

    /// Given a saved history being loaded
    /// When another connection rewrites it in the middle of the load, giving the same numbers to
    ///      other matches
    /// Then the load has the history as it was: no row takes the facts of another match.
    #[test]
    fn a_history_rewritten_during_a_load_is_not_mixed_into_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save.db");
        let history = history_of(3);
        persist_stats_state(GameDatabase::open(&path).unwrap().conn(), &history).unwrap();
        let mut other = history.clone();
        for record in &mut other.player_matches {
            record.fixture_id.push_str("-rewritten");
            record.goals = 9;
        }

        let loaded = load_during(&path, |conn| replace_stats_state(conn, &other).unwrap());

        assert_eq!(loaded.player_matches, history.player_matches);
        assert_eq!(loaded.team_matches, history.team_matches);
    }

    /// Given a saved history
    /// When one of its records is appended again
    /// Then the save fails, as it did when each row spelled out its match: a fixture has one record
    ///      of each player.
    #[test]
    fn the_same_record_twice_is_refused() {
        let db = test_db();
        let mut stats = history_of(3);
        persist_stats_state(db.conn(), &stats).unwrap();
        stats.player_matches.push(stats.player_matches[0].clone());

        let result = persist_stats_state(db.conn(), &stats);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_WRITE_ERROR);
    }

    /// Given a file whose rows point at a match it no longer holds
    /// When it is loaded
    /// Then the load fails, rather than leave those rows out.
    #[test]
    fn a_row_that_points_at_no_match_fails_the_load() {
        let db = test_db();
        persist_stats_state(db.conn(), &history_of(2)).unwrap();
        db.conn()
            .execute("DELETE FROM match_stat_matches WHERE id = 1", [])
            .unwrap();

        let result = load_stats_state(db.conn());

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_LOAD_ERROR);
    }

    /// Given a file holding different records than memory, when memory is saved, then the file
    /// ends up holding exactly memory: a file that disagrees is rewritten, not appended to.
    #[test]
    fn a_file_that_disagrees_with_memory_is_rewritten_in_full() {
        let db = test_db();
        persist_stats_state(db.conn(), &history_of(5)).unwrap();
        let mut elsewhere = StatsState::default();
        for n in 0..8 {
            elsewhere.append(a_match(&format!("other-{n}")));
        }

        persist_stats_state(db.conn(), &elsewhere).unwrap();

        let loaded = load_stats_state(db.conn()).unwrap();
        assert_eq!(loaded.player_matches.len(), elsewhere.player_matches.len());
        assert!(
            loaded
                .player_matches
                .iter()
                .all(|r| r.fixture_id.starts_with("other-"))
        );
        let matches: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM match_stat_matches", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(matches, 8, "the matches of the old history are gone too");
    }

    /// A match played on `date`, with the fixture named so that it sorts by name the same way.
    fn a_match_on(fixture: &str, date: &str) -> StatsState {
        let mut played = a_match(fixture);
        for record in &mut played.player_matches {
            record.date = date.to_string();
        }
        for record in &mut played.team_matches {
            record.date = date.to_string();
        }
        played
    }

    /// Given ten matches saved in the order they were played, the last one a postponed fixture
    /// dated before the others,
    /// When the file is loaded and the loaded state is saved again,
    /// Then nothing is written, and one more match writes only its own 25 rows.
    #[test]
    fn the_first_save_after_a_load_writes_nothing() {
        let db = test_db();
        let mut stats = StatsState::default();
        for day in 10..19 {
            stats.append(a_match_on(
                &format!("fixture-{day}"),
                &format!("2025-08-{day}"),
            ));
        }
        stats.append(a_match_on("fixture-postponed", "2025-08-01"));
        persist_stats_state(db.conn(), &stats).unwrap();

        let mut loaded = load_stats_state(db.conn()).unwrap();
        let after_load = rows_written_by(db.conn(), || {
            persist_stats_state(db.conn(), &loaded).unwrap();
        });
        loaded.append(a_match_on("fixture-next", "2025-08-20"));
        let after_one_more = rows_written_by(db.conn(), || {
            persist_stats_state(db.conn(), &loaded).unwrap();
        });

        assert_eq!(
            after_load, 0,
            "the first save after a load rewrote the history"
        );
        assert_eq!(after_one_more, 25);
    }

    /// Given a file holding more than memory, when memory is saved, then the extra is removed.
    #[test]
    fn a_shorter_history_removes_what_it_no_longer_holds() {
        let db = test_db();
        persist_stats_state(db.conn(), &history_of(9)).unwrap();
        let shorter = history_of(4);

        persist_stats_state(db.conn(), &shorter).unwrap();

        assert_same_records(&load_stats_state(db.conn()).unwrap(), &shorter);
    }

    /// Given a file already holding a history of 400, 2,000 and 10,000 matches (24 rows each),
    /// When one more match is saved the old way (rewrite everything) and the new way,
    /// Then the time of each is printed: the new one stays flat as the history grows.
    ///
    /// `cargo test --release -p db --lib a_save_costs_the_new_match_not_the_history -- --ignored --nocapture`
    #[test]
    #[ignore = "measurement, run by hand in release mode"]
    fn a_save_costs_the_new_match_not_the_history() {
        use std::time::Instant;

        for held in [400, 2_000, 10_000] {
            let mut stats = history_of(held);
            let rewriting = test_db();
            let incremental = test_db();
            replace_stats_state(rewriting.conn(), &stats).unwrap();
            persist_stats_state(incremental.conn(), &stats).unwrap();
            stats.append(a_match("fixture-newest"));

            let started = Instant::now();
            replace_stats_state(rewriting.conn(), &stats).unwrap();
            let rewrite = started.elapsed();
            let started = Instant::now();
            persist_stats_state(incremental.conn(), &stats).unwrap();
            let incremental_time = started.elapsed();

            eprintln!(
                "{held} matches held: rewrite {rewrite:.2?}, incremental {incremental_time:.2?}"
            );
        }
    }

    #[test]
    fn test_replace_stats_state_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();
        let stats = StatsState::default();

        let result = replace_stats_state(&conn, &stats);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_WRITE_ERROR);
    }

    #[test]
    fn test_load_stats_state_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();

        let result = load_stats_state(&conn);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_LOAD_ERROR);
    }
}
