use crate::json_column::{self, Cell};
use crate::repositories::{competition_repo, league_repo};
use domain::league::League;
use domain::player::PlayerSeasonStats;
use ofm_core::end_of_season::club_league_table_in;
use rusqlite::{Connection, params};
use rusqlite_migration::{HookError, HookResult};

const MIGRATION_FAILED: &str = "be.error.gameDatabase.migrationFailed";

/// A player whose league counter is still the single one from before v066.
struct PendingPlayer {
    id: String,
    club: Option<String>,
    stats_json: String,
    league_json: Option<String>,
}

/// [`backfill_pending`] for a save already at v066 or later whose players it never reached: an
/// older build migrated the tables and stopped there.
pub(crate) fn backfill(conn: &Connection) -> HookResult {
    let transaction = conn.unchecked_transaction()?;
    backfill_pending(&transaction)?;
    Ok(transaction.commit()?)
}

/// Finish v066 for the players it left pending, inside the caller's transaction.
/// The old counter cannot reveal past divisions, so its total belongs to the current club's
/// league. Normal repository loading preserves and quarantines malformed legacy JSON.
pub(crate) fn backfill_pending(transaction: &Connection) -> HookResult {
    let pending = pending_players(transaction)?;
    if pending.is_empty() {
        return Ok(());
    }
    let competitions = competitions_of(transaction).map_err(|key| {
        if transaction.is_autocommit() {
            undone_by_sqlite()
        } else {
            HookError::Hook(key)
        }
    })?;
    for player in pending {
        let mut by_competition = std::collections::BTreeMap::new();
        if let Some(league) = player
            .club
            .as_deref()
            .and_then(|club| club_league_table_in(&competitions, club))
        {
            let stats = json_column::read_optional::<PlayerSeasonStats>(
                transaction,
                Cell::new("players", &player.id, "league_stats"),
                player.league_json.as_deref(),
            )
            .unwrap_or_else(|| {
                json_column::read(
                    transaction,
                    Cell::new("players", &player.id, "stats"),
                    &player.stats_json,
                )
            });
            by_competition.insert(league.id.clone(), stats);
        }
        let saved = serde_json::to_string(&by_competition)
            .map_err(|_| HookError::Hook(MIGRATION_FAILED.to_string()))?;
        // Setting aside a cell that does not read is allowed to fail, but not to undo the upgrade
        // unnoticed: what follows would be written to the old tables, outside any transaction.
        if transaction.is_autocommit() {
            return Err(undone_by_sqlite());
        }
        transaction.execute(
            "UPDATE players SET league_stats_by_competition = ?1 WHERE id = ?2 AND league_stats_by_competition IS NULL",
            params![saved, player.id],
        )?;
    }
    Ok(())
}

/// SQLite ends a transaction by itself only when it could not write to the disk, and the cause is
/// lost by the time it is noticed here. A full disk is the usual one, and the one a player can act
/// on.
fn undone_by_sqlite() -> HookError {
    HookError::RusqliteError(rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
        Some("the upgrade was undone while a cell was set aside".to_string()),
    ))
}

fn pending_players(conn: &Connection) -> rusqlite::Result<Vec<PendingPlayer>> {
    conn.prepare(
        "SELECT id, team_id, stats, league_stats FROM players WHERE league_stats_by_competition IS NULL",
    )?
    .query_map([], |row| {
        Ok(PendingPlayer {
            id: row.get(0)?,
            club: row.get(1)?,
            stats_json: row.get(2)?,
            league_json: row.get(3)?,
        })
    })?
    .collect()
}

fn competitions_of(conn: &Connection) -> Result<Vec<League>, String> {
    let mut competitions = competition_repo::load_competitions(conn)?;
    if competitions.is_empty()
        && let Some(league) = league_repo::load_league(conn)?
    {
        competitions.push(league);
    }
    Ok(competitions)
}

#[cfg(test)]
mod tests {
    use crate::game_database::GameDatabase;
    use rusqlite::{Connection, params};

    /// Given a v065 save with malformed participants but a readable league table,
    /// when the save upgrades, then it retains its totals and quarantines the original JSON.
    #[test]
    fn upgrading_league_stats_preserves_a_recoverable_competition() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recoverable.db");
        let mut conn = Connection::open(&path).unwrap();
        crate::migrations::all_migrations()
            .to_version(&mut conn, 65)
            .unwrap();
        conn.execute("INSERT INTO competitions (id, name, season, participant_ids_json, standings_json)
            VALUES ('division', 'Division', 2025, 'broken json', ?1)",
            params![r#"[{"team_id":"club","played":10,"won":5,"drawn":1,"lost":4,"goals_for":15,"goals_against":12,"points":16}]"#],
        ).unwrap();
        conn.execute("INSERT INTO players (id, match_name, full_name, date_of_birth, nationality,
            position, attributes, team_id, league_stats)
            VALUES ('p', 'P', 'Player', '2000-01-01', 'ENG', 'Forward', '{}', 'club', '{\"goals\":10}')", [],).unwrap();
        drop(conn);

        let reader = GameDatabase::open_save(&path).unwrap();
        let saved: String = reader
            .conn()
            .query_row(
                "SELECT league_stats_by_competition FROM players WHERE id = 'p'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let value: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(value["division"]["goals"], 10);
        let raw: String = reader
            .conn()
            .query_row(
                "SELECT raw FROM unreadable_records WHERE table_name = 'competitions'
             AND row_id = 'division' AND column_name = 'participant_ids_json'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(raw, "broken json");
        drop(reader);
        let reader = GameDatabase::open_save(&path).unwrap();
        let reloaded: String = reader
            .conn()
            .query_row(
                "SELECT league_stats_by_competition FROM players WHERE id = 'p'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(reloaded, saved);
    }
}
