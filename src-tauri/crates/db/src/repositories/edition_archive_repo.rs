use domain::edition_archive::CompletedEdition;
use rusqlite::{Connection, params};
use std::collections::HashSet;

const GAME_PERSISTENCE_LOAD_ERROR: &str = "be.error.gamePersistence.loadFailed";
const GAME_PERSISTENCE_WRITE_ERROR: &str = "be.error.gamePersistence.writeFailed";

/// Insert-only: a recorded edition is frozen, so an existing row is never rewritten or deleted,
/// and one the file already holds is not serialized again: a save costs the editions finished
/// since the last one, not the whole career's. Serializes every new record before the first insert
/// and relies on the caller's transaction (`write_game`) for all-or-nothing writes.
pub(crate) fn persist_new_editions(
    conn: &Connection,
    editions: &[CompletedEdition],
) -> Result<(), String> {
    let new_editions = editions_not_held(conn, editions)?;
    let records = new_editions
        .iter()
        .map(|edition| {
            serde_json::to_string(edition).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (edition, record_json) in new_editions.iter().zip(records) {
        conn.execute(
            "INSERT OR IGNORE INTO competition_edition_archive (competition_id, season, record_json)
             VALUES (?1, ?2, ?3)",
            params![edition.competition_id, edition.season, record_json],
        )
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    }
    Ok(())
}

/// The editions with no row in the file yet, judged by their key alone, in the order given.
fn editions_not_held<'a>(
    conn: &Connection,
    editions: &'a [CompletedEdition],
) -> Result<Vec<&'a CompletedEdition>, String> {
    let write_error = |_| GAME_PERSISTENCE_WRITE_ERROR.to_string();
    let mut stmt = conn
        .prepare("SELECT competition_id, season FROM competition_edition_archive")
        .map_err(write_error)?;
    let held: HashSet<(String, u32)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(write_error)?
        .collect::<Result<_, _>>()
        .map_err(write_error)?;
    Ok(editions
        .iter()
        .filter(|edition| !held.contains(&(edition.competition_id.clone(), edition.season)))
        .collect())
}

pub fn load_editions(conn: &Connection) -> Result<Vec<CompletedEdition>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT record_json FROM competition_edition_archive ORDER BY competition_id, season",
        )
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;
    stmt.query_map([], |row| row.get::<_, String>(0))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?
        .map(|row| {
            let json = row.map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;
            serde_json::from_str(&json).map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_database::GameDatabase;
    use crate::repositories::competition_repo;
    use domain::league::{League, StandingEntry};

    fn edition(competition_id: &str, season: u32, champion: &str) -> CompletedEdition {
        CompletedEdition {
            competition_id: competition_id.into(),
            season,
            completed_on: "2033-06-30".into(),
            champion_id: champion.into(),
            participant_ids: vec!["a".into(), "b".into()],
            standings: vec![StandingEntry {
                points: 7,
                goals_for: 5,
                ..StandingEntry::new(champion.into())
            }],
            groups: Vec::new(),
            knockout_rounds: Vec::new(),
            fixtures: Vec::new(),
        }
    }

    fn json(editions: &[CompletedEdition]) -> serde_json::Value {
        serde_json::to_value(editions).unwrap()
    }

    /// Given non-default editions, when saved and reloaded, then every field survives.
    #[test]
    fn editions_survive_sqlite_reload() {
        let db = GameDatabase::open_in_memory().unwrap();
        let saved = vec![
            edition("ar-d1-apertura", 2033, "a"),
            edition("ar-cup", 2033, "b"),
        ];
        persist_new_editions(db.conn(), &saved).unwrap();
        let mut loaded = load_editions(db.conn()).unwrap();
        loaded.sort_by(|x, y| x.competition_id.cmp(&y.competition_id));
        let mut expected = saved;
        expected.sort_by(|x, y| x.competition_id.cmp(&y.competition_id));
        assert_eq!(json(&loaded), json(&expected));
    }

    /// Given a recorded edition, when competitions are replaced, then the archive remains.
    #[test]
    fn replacing_competitions_does_not_delete_the_archive() {
        let db = GameDatabase::open_in_memory().unwrap();
        persist_new_editions(db.conn(), &[edition("ar-d1-apertura", 2033, "a")]).unwrap();
        competition_repo::replace_competitions(
            db.conn(),
            &[League::new(
                "ar-d1-apertura".into(),
                "Opening".into(),
                2034,
                &["a".into(), "b".into()],
            )],
        )
        .unwrap();
        assert_eq!(load_editions(db.conn()).unwrap().len(), 1);
    }

    /// Given a recorded edition, when a different record claims its key, then the first record wins.
    #[test]
    fn a_recorded_edition_is_never_rewritten() {
        let db = GameDatabase::open_in_memory().unwrap();
        persist_new_editions(db.conn(), &[edition("ar-d1-apertura", 2033, "a")]).unwrap();
        persist_new_editions(db.conn(), &[edition("ar-d1-apertura", 2033, "b")]).unwrap();
        let loaded = load_editions(db.conn()).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].champion_id, "a");
    }

    /// Given a file that holds a league's 2033 edition,
    /// When a career with that edition, the league's 2034 one and a cup's 2033 one is saved,
    /// Then only the two the file lacks are written: neither the same season of another
    ///      competition nor another season of the same one passes for the edition held.
    #[test]
    fn only_editions_the_file_lacks_are_written_again() {
        let db = GameDatabase::open_in_memory().unwrap();
        persist_new_editions(db.conn(), &[edition("eng-1", 2033, "a")]).unwrap();
        let career = [
            edition("eng-1", 2033, "a"),
            edition("eng-1", 2034, "b"),
            edition("eng-cup", 2033, "a"),
        ];

        let to_write: Vec<(&str, u32)> = editions_not_held(db.conn(), &career)
            .unwrap()
            .into_iter()
            .map(|edition| (edition.competition_id.as_str(), edition.season))
            .collect();
        persist_new_editions(db.conn(), &career).unwrap();

        assert_eq!(to_write, [("eng-1", 2034), ("eng-cup", 2033)]);
        assert_eq!(load_editions(db.conn()).unwrap().len(), 3);
    }

    /// Given a corrupt record, when loaded, then load fails through the translated error.
    #[test]
    fn corrupt_archive_record_is_not_silently_dropped() {
        let db = GameDatabase::open_in_memory().unwrap();
        db.conn()
            .execute(
                "INSERT INTO competition_edition_archive VALUES ('x', 1, '{not json')",
                [],
            )
            .unwrap();
        assert_eq!(
            load_editions(db.conn()).unwrap_err(),
            "be.error.gamePersistence.loadFailed"
        );
    }
}
