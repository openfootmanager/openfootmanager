use crate::json_column::{self, Cell};
use crate::stored_enum::{StoredEnum, stored_enum};
use std::borrow::Borrow;
use std::collections::HashMap;

use domain::player::{Footedness, Player, PlayerAttributes, PlayerMedia, Position, SquadRole};
use domain::team::TrainingFocus;
use rusqlite::{Connection, params};

const GAME_PERSISTENCE_LOAD_ERROR: &str = "be.error.gamePersistence.loadFailed";
const GAME_PERSISTENCE_WRITE_ERROR: &str = "be.error.gamePersistence.writeFailed";

/// Insert or replace a player row.
pub fn upsert_player(conn: &Connection, p: &Player) -> Result<(), String> {
    let attrs_json = serde_json::to_string(&p.attributes)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let injury_json = p
        .injury
        .as_ref()
        .map(|i| serde_json::to_string(i).unwrap_or_default());
    let traits_json =
        serde_json::to_string(&p.traits).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let stats_json =
        serde_json::to_string(&p.stats).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let league_stats_by_competition_json = serde_json::to_string(&p.league_stats_by_competition)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let career_json =
        serde_json::to_string(&p.career).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let season_stints_json = serde_json::to_string(&p.season_stints)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let movement_history_json = serde_json::to_string(&p.movement_history[..])
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let offers_json = serde_json::to_string(&p.transfer_offers)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let loan_offers_json = serde_json::to_string(&p.loan_offers)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let active_loan_json = p
        .active_loan
        .as_ref()
        .map(|loan| serde_json::to_string(loan).unwrap_or_default());
    let authored_value_json = p
        .authored_value
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let morale_core_json = serde_json::to_string(&p.morale_core)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let media_json =
        serde_json::to_string(&p.media).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let position_str = p.position.stored().to_string();
    let natural_position_str = p.natural_position.stored().to_string();
    let alt_positions_json = serde_json::to_string(&p.alternate_positions)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let footedness_str = p.footedness.stored().to_string();
    let training_focus_str: Option<String> =
        p.training_focus.as_ref().map(|f| f.stored().to_string());

    let write_failed = |error: rusqlite::Error| {
        // The player sees only the key, so the log is the one place the real
        // cause can survive. #498 spent months as "save stops working" because
        // this used to be dropped.
        log::error!(
            "[player_repo] writing player {} (team {:?}, jersey {:?}) failed: {error}",
            p.id,
            p.team_id,
            p.jersey_number
        );
        GAME_PERSISTENCE_WRITE_ERROR.to_string()
    };
    // Cached: a save writes every player in the world, and would otherwise parse this for each.
    conn.prepare_cached(
        "INSERT INTO players
         (id, match_name, full_name, date_of_birth, nationality, football_nation, birth_country, position,
          attributes, condition, morale, injury, team_id, retired, traits,
          contract_end, wage, market_value, stats, career,
          transfer_listed, loan_listed, transfer_offers, alternate_positions,
          natural_position, training_focus, morale_core, footedness, weak_foot, fitness, squad_role,
          ovr, potential, media_json, jersey_number, loan_offers, active_loan, movement_history,
          contract_start, league_stats_by_competition, season_stints, authored_value,
          protected_from_leaving, free_since)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38, ?39, ?40, ?41, ?42, ?43, ?44)
         ON CONFLICT(id) DO UPDATE SET
           match_name = excluded.match_name,
           full_name = excluded.full_name,
           date_of_birth = excluded.date_of_birth,
           nationality = excluded.nationality,
           football_nation = excluded.football_nation,
           birth_country = excluded.birth_country,
           position = excluded.position,
           attributes = excluded.attributes,
           condition = excluded.condition,
           morale = excluded.morale,
           injury = excluded.injury,
           team_id = excluded.team_id,
           retired = excluded.retired,
           traits = excluded.traits,
           contract_start = excluded.contract_start,
           contract_end = excluded.contract_end,
           wage = excluded.wage,
           market_value = excluded.market_value,
           stats = excluded.stats,
           career = excluded.career,
           transfer_listed = excluded.transfer_listed,
           loan_listed = excluded.loan_listed,
           transfer_offers = excluded.transfer_offers,
           alternate_positions = excluded.alternate_positions,
           natural_position = excluded.natural_position,
           training_focus = excluded.training_focus,
           morale_core = excluded.morale_core,
           footedness = excluded.footedness,
           weak_foot = excluded.weak_foot,
           fitness = excluded.fitness,
           squad_role = excluded.squad_role,
           ovr = excluded.ovr,
           potential = excluded.potential,
           media_json = excluded.media_json,
           jersey_number = excluded.jersey_number,
           loan_offers = excluded.loan_offers,
           active_loan = excluded.active_loan,
           movement_history = excluded.movement_history,
           league_stats_by_competition = excluded.league_stats_by_competition,
           season_stints = excluded.season_stints,
           authored_value = excluded.authored_value,
           protected_from_leaving = excluded.protected_from_leaving,
           free_since = excluded.free_since",
    )
    .map_err(write_failed)?
    .execute(params![
            p.id,
            p.match_name,
            p.full_name,
            p.date_of_birth,
            p.nationality,
            p.football_nation,
            p.birth_country,
            position_str,
            attrs_json,
            p.condition,
            p.morale,
            injury_json,
            p.team_id,
            p.retired as i32,
            traits_json,
            p.contract_end(),
            p.wage(),
            p.market_value as i64,
            stats_json,
            career_json,
            p.transfer_listed as i32,
            p.loan_listed as i32,
            offers_json,
            alt_positions_json,
            natural_position_str,
            training_focus_str,
            morale_core_json,
            footedness_str,
            p.weak_foot,
            p.fitness,
            p.squad_role.stored().to_string(),
            p.ovr as i64,
            p.potential as i64,
            media_json,
            p.jersey_number.map(|n| n as i64),
            loan_offers_json,
            active_loan_json,
            movement_history_json,
            p.contract_start(),
            league_stats_by_competition_json,
            season_stints_json,
            authored_value_json,
            p.protected_from_leaving as i32,
            p.free_since,
        ])
    .map_err(write_failed)?;
    Ok(())
}

/// Insert or replace multiple players.
///
/// Shirt numbers are unique per club (`idx_players_team_jersey`), and SQLite
/// checks that index after every row rather than at commit. So a roster that
/// is valid as a whole can still collide halfway through being written: a
/// newcomer who takes #16 is written while the leaver's stored row still holds
/// it, and a swap collides whichever player is written first (#498). The fix
/// is to clear the stored number of every player here whose club or number
/// changed, then write the real values.
///
/// Only rows in `players` are cleared, so a partial roster never wipes anyone
/// else's number, and two players who really do claim one shirt still fail.
/// The caller holds the transaction (`write_game_to_connection`), so a failure
/// leaves no row half-cleared.
pub fn upsert_players<P: Borrow<Player>>(conn: &Connection, players: &[P]) -> Result<(), String> {
    vacate_changed_shirts(conn, players)?;
    for p in players {
        upsert_player(conn, p.borrow())?;
    }
    Ok(())
}

fn vacate_changed_shirts<P: Borrow<Player>>(
    conn: &Connection,
    players: &[P],
) -> Result<(), String> {
    let write_failed = |error: rusqlite::Error| {
        log::error!("[player_repo] clearing changed shirt numbers failed: {error}");
        GAME_PERSISTENCE_WRITE_ERROR.to_string()
    };
    let mut stored_shirts = conn
        .prepare("SELECT id, team_id, jersey_number FROM players WHERE jersey_number IS NOT NULL")
        .map_err(write_failed)?;
    let stored: HashMap<String, (Option<String>, i64)> = stored_shirts
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .map_err(write_failed)?
        .collect::<Result<_, _>>()
        .map_err(write_failed)?;

    let mut vacate = conn
        .prepare("UPDATE players SET jersey_number = NULL WHERE id = ?1")
        .map_err(write_failed)?;
    for player in players {
        let player = player.borrow();
        let Some((stored_team, stored_jersey)) = stored.get(&player.id) else {
            continue;
        };
        let unchanged = *stored_team == player.team_id
            && Some(*stored_jersey) == player.jersey_number.map(i64::from);
        if !unchanged {
            vacate.execute(params![player.id]).map_err(write_failed)?;
        }
    }
    Ok(())
}

stored_enum!(Position {
    Goalkeeper => "Goalkeeper",
    Defender => "Defender",
    Midfielder => "Midfielder",
    Forward => "Forward",
    RightBack => "RightBack",
    CenterBack => "CenterBack",
    LeftBack => "LeftBack",
    RightWingBack => "RightWingBack",
    LeftWingBack => "LeftWingBack",
    DefensiveMidfielder => "DefensiveMidfielder",
    CentralMidfielder => "CentralMidfielder",
    AttackingMidfielder => "AttackingMidfielder",
    RightMidfielder => "RightMidfielder",
    LeftMidfielder => "LeftMidfielder",
    RightWinger => "RightWinger",
    LeftWinger => "LeftWinger",
    Striker => "Striker",
});

stored_enum!(Footedness {
    Left => "Left",
    Right => "Right",
    Both => "Both",
});

stored_enum!(SquadRole {
    Senior => "Senior",
    Youth => "Youth",
});

/// A name no variant has loads as a midfielder. Also reads youth scouting's target position in
/// `game_persistence`, which is written the same way; one parser, so the two cannot drift apart.
pub(crate) fn parse_position(s: &str) -> Position {
    Position::from_stored(s).unwrap_or(Position::Midfielder)
}

/// A name no variant has loads as right-footed.
fn parse_footedness(s: &str) -> Footedness {
    Footedness::from_stored(s).unwrap_or(Footedness::Right)
}

/// A name no variant has loads as a senior.
fn parse_squad_role(s: &str) -> SquadRole {
    SquadRole::from_stored(s).unwrap_or(SquadRole::Senior)
}

/// A name no variant has loads as no training focus. The stored names are `team_repo`'s.
fn parse_training_focus(s: &str) -> Option<TrainingFocus> {
    TrainingFocus::from_stored(s)
}

/// Load all players.
pub fn load_all_players(conn: &Connection) -> Result<Vec<Player>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, match_name, full_name, date_of_birth, nationality, football_nation, birth_country, position,
                    attributes, condition, morale, injury, team_id, retired, traits,
                    contract_end, wage, market_value, stats, career,
                    transfer_listed, loan_listed, transfer_offers, alternate_positions,
                    natural_position, training_focus, morale_core, footedness, weak_foot, fitness, squad_role,
                    ovr, potential, COALESCE(media_json, '{}'), jersey_number,
                    COALESCE(loan_offers, '[]'), active_loan,
                    COALESCE(movement_history, '[]'),
                    contract_start, COALESCE(league_stats_by_competition, '{}'),
                    COALESCE(season_stints, '{}'), authored_value,
                    protected_from_leaving, free_since
             FROM players",
        )
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let rows = stmt
        .query_map([], |row| row_to_player(conn, row))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let mut players = Vec::new();
    for row in rows {
        players.push(row.map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?);
    }
    Ok(players)
}

/// Load players by team id.
pub fn load_players_by_team(conn: &Connection, team_id: &str) -> Result<Vec<Player>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, match_name, full_name, date_of_birth, nationality, football_nation, birth_country, position,
                    attributes, condition, morale, injury, team_id, retired, traits,
                    contract_end, wage, market_value, stats, career,
                    transfer_listed, loan_listed, transfer_offers, alternate_positions,
                    natural_position, training_focus, morale_core, footedness, weak_foot, fitness, squad_role,
                    ovr, potential, COALESCE(media_json, '{}'), jersey_number,
                    COALESCE(loan_offers, '[]'), active_loan,
                    COALESCE(movement_history, '[]'),
                    contract_start, COALESCE(league_stats_by_competition, '{}'),
                    COALESCE(season_stints, '{}'), authored_value,
                    protected_from_leaving, free_since
             FROM players WHERE team_id = ?1",
        )
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let rows = stmt
        .query_map(params![team_id], |row| row_to_player(conn, row))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let mut players = Vec::new();
    for row in rows {
        players.push(row.map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?);
    }
    Ok(players)
}

fn row_to_player(conn: &Connection, row: &rusqlite::Row) -> rusqlite::Result<Player> {
    let id: String = row.get(0)?;
    // A JSON column that does not parse reads as its default and is kept in unreadable_records,
    // never silently lost (`json_column`).
    let cell = |column: &'static str| Cell::new("players", &id, column);
    let position_str: String = row.get(7)?;
    let attrs_json: String = row.get(8)?;
    let injury_json: Option<String> = row.get(11)?;
    let retired: i32 = row.get(13).unwrap_or(0);
    let traits_json: String = row.get(14)?;
    let stats_json: String = row.get(18)?;
    let league_stats_by_competition_json: String = row.get(39)?;
    let season_stints_json: String = row.get(40)?;
    let authored_value_json: Option<String> = row.get(41)?;
    let protected_from_leaving: i32 = row.get(42)?;
    let stats: domain::player::PlayerSeasonStats =
        json_column::read(conn, cell("stats"), &stats_json);
    let career_json: String = row.get(19)?;
    let offers_json: String = row.get(22)?;
    let alt_positions_json: String = row.get(23)?;
    let natural_position_str: String = row.get(24)?;
    let training_focus_str: Option<String> = row.get(25)?;
    let morale_core_json: String = row.get(26)?;
    let footedness_str: String = row.get(27)?;
    let weak_foot: u8 = row.get(28)?;
    let fitness: u8 = row.get(29).unwrap_or(75); // default 75 for saves before V13
    let squad_role_str: String = row.get(30).unwrap_or_else(|_| "Senior".to_string());
    let ovr: u8 = row.get::<_, i64>(31).unwrap_or(0) as u8; // default 0 for saves before V20
    let potential: u8 = row.get::<_, i64>(32).unwrap_or(0) as u8; // default 0 for saves before V20
    let media_json: String = row.get(33).unwrap_or_else(|_| "{}".to_string());
    let jersey_number: Option<u8> = match row.get::<_, Option<i64>>(34)? {
        Some(n) if (1..=99).contains(&n) => Some(n as u8),
        Some(_) => {
            return Err(rusqlite::Error::FromSqlConversionFailure(
                34,
                rusqlite::types::Type::Integer,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid players.jersey_number: expected NULL or 1..=99",
                )),
            ));
        }
        None => None,
    };
    let loan_offers_json: String = row.get(35).unwrap_or_else(|_| "[]".to_string());
    let active_loan_json: Option<String> = row.get(36).unwrap_or(None);
    let movement_history_json: String = row.get(37).unwrap_or_else(|_| "[]".to_string());
    let transfer_listed_int: i32 = row.get(20)?;
    let loan_listed_int: i32 = row.get(21)?;
    let market_value_i64: i64 = row.get(17)?;

    let position = parse_position(&position_str);
    let natural_position = if natural_position_str.is_empty() {
        position.clone()
    } else {
        parse_position(&natural_position_str)
    };

    let mut player = Player {
        id: id.clone(),
        match_name: row.get(1)?,
        full_name: row.get(2)?,
        date_of_birth: row.get(3)?,
        nationality: row.get(4)?,
        football_nation: row.get(5)?,
        birth_country: row.get(6)?,
        media: json_column::read_or_else(
            conn,
            cell("media_json"),
            &media_json,
            PlayerMedia::default,
        ),
        position,
        natural_position,
        alternate_positions: json_column::read(
            conn,
            cell("alternate_positions"),
            &alt_positions_json,
        ),
        footedness: parse_footedness(&footedness_str),
        weak_foot,
        attributes: json_column::read_or_else(conn, cell("attributes"), &attrs_json, || {
            PlayerAttributes {
                pace: 50,
                stamina: 50,
                strength: 50,
                agility: 50,
                passing: 50,
                shooting: 50,
                tackling: 50,
                dribbling: 50,
                defending: 50,
                positioning: 50,
                vision: 50,
                decisions: 50,
                composure: 50,
                aggression: 50,
                teamwork: 50,
                leadership: 50,
                handling: 50,
                reflexes: 50,
                aerial: 50,
            }
        }),
        condition: row.get(9)?,
        morale: row.get(10)?,
        fitness,
        injury: json_column::read_optional(conn, cell("injury"), injury_json.as_deref()),
        team_id: row.get(12)?,
        retired: retired != 0,
        squad_role: parse_squad_role(&squad_role_str),
        traits: json_column::read(conn, cell("traits"), &traits_json),
        ovr,
        potential,
        market_value: market_value_i64 as u64,
        authored_value: json_column::read_optional(
            conn,
            cell("authored_value"),
            authored_value_json.as_deref(),
        ),
        stats,
        league_stats_by_competition: json_column::read(
            conn,
            cell("league_stats_by_competition"),
            &league_stats_by_competition_json,
        ),
        career: json_column::read(conn, cell("career"), &career_json),
        season_stints: json_column::read(conn, cell("season_stints"), &season_stints_json),
        protected_from_leaving: protected_from_leaving != 0,
        free_since: row.get(43)?,
        // The contract columns are read only as a legacy input: they describe a contract
        // for a save from before the ledger, and are ignored once the entries hold one.
        movement_history: domain::contract_ledger::MovementLedger::restore(
            json_column::read(conn, cell("movement_history"), &movement_history_json),
            row.get(38)?,
            row.get(15)?,
            row.get(16)?,
        ),
        training_focus: training_focus_str.and_then(|s| parse_training_focus(&s)),
        transfer_listed: transfer_listed_int != 0,
        loan_listed: loan_listed_int != 0,
        transfer_offers: json_column::read(conn, cell("transfer_offers"), &offers_json),
        loan_offers: json_column::read(conn, cell("loan_offers"), &loan_offers_json),
        active_loan: json_column::read_optional(
            conn,
            cell("active_loan"),
            active_loan_json.as_deref(),
        ),
        morale_core: json_column::read(conn, cell("morale_core"), &morale_core_json),
        jersey_number,
    };
    // The flat contract fields are derived from the ledger, so a save from before
    // the ledger needs its one entry made before anything reads them.
    player.adopt_legacy_contract();
    Ok(player)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::negotiation::{ClubMood, NegotiationMood};

    /// Given a stored name no variant has (a newer save's, or damaged)
    /// When it is read
    /// Then it loads as the default this repository names, so the save still opens.
    #[test]
    fn a_player_enum_name_no_variant_has_loads_as_the_default() {
        assert_eq!(parse_position("NoSuchPosition"), Position::Midfielder);
        assert_eq!(parse_footedness("NoSuchFoot"), Footedness::Right);
        assert_eq!(parse_squad_role("NoSuchRole"), SquadRole::Senior);
        assert_eq!(parse_training_focus("NoSuchFocus"), None);
    }
    use crate::game_database::GameDatabase;
    use domain::player::{
        ActiveLoan, AuthoredValue, Injury, LoanOffer, LoanOfferStatus, PlayerIssue,
        PlayerIssueCategory, PlayerMoraleCore, PlayerMovementEntry, PlayerMovementKind,
        TransferOffer, TransferOfferStatus,
    };
    use rusqlite::Connection;

    /// Pins the stored name of every position.
    /// The case list also generates an exhaustive match for new variants.
    /// The cells kept in unreadable_records: (table, row, column, raw text).
    fn kept_cells(conn: &Connection) -> Vec<(String, String, String, String)> {
        let mut statement = conn
            .prepare("SELECT table_name, row_id, column_name, raw FROM unreadable_records")
            .unwrap();
        statement
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// Given a player whose career column does not parse
    /// When he is loaded, saved back and loaded again
    /// Then the career reads as empty so the save still plays, but its text is kept, with the
    ///      player and the column, and the save that writes the empty career over the column does
    ///      not lose it
    #[test]
    fn a_career_that_does_not_parse_is_kept_not_lost() {
        let db = test_db();
        let player = sample_player("p-corrupt", Some("team-1"));
        upsert_player(db.conn(), &player).unwrap();
        let corrupt = r#"[{"season": 2024, "appearances": oops"#;
        db.conn()
            .execute(
                "UPDATE players SET career = ?1 WHERE id = 'p-corrupt'",
                [corrupt],
            )
            .unwrap();

        let loaded = load_all_players(db.conn()).unwrap().remove(0);
        assert!(loaded.career.is_empty(), "the save still loads and plays");
        upsert_player(db.conn(), &loaded).unwrap();
        load_all_players(db.conn()).unwrap();

        let stored: String = db
            .conn()
            .query_row(
                "SELECT career FROM players WHERE id = 'p-corrupt'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "[]", "the save wrote the default over the column");
        assert_eq!(
            kept_cells(db.conn()),
            vec![(
                "players".to_string(),
                "p-corrupt".to_string(),
                "career".to_string(),
                corrupt.to_string()
            )],
            "and the original is kept, once"
        );
    }

    /// Given a player whose every JSON column parses
    /// When he is loaded
    /// Then nothing is kept in unreadable_records
    #[test]
    fn a_player_who_reads_keeps_nothing() {
        let db = test_db();
        upsert_player(db.conn(), &sample_player("p-fine", Some("team-1"))).unwrap();

        load_all_players(db.conn()).unwrap();

        assert!(kept_cells(db.conn()).is_empty());
    }

    #[test]
    fn positions_are_stored_by_name() {
        use Position as P;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                P::Goalkeeper; [
                    ("Goalkeeper", P::Goalkeeper),
                    ("Defender", P::Defender),
                    ("Midfielder", P::Midfielder),
                    ("Forward", P::Forward),
                    ("RightBack", P::RightBack),
                    ("CenterBack", P::CenterBack),
                    ("LeftBack", P::LeftBack),
                    ("RightWingBack", P::RightWingBack),
                    ("LeftWingBack", P::LeftWingBack),
                    ("DefensiveMidfielder", P::DefensiveMidfielder),
                    ("CentralMidfielder", P::CentralMidfielder),
                    ("AttackingMidfielder", P::AttackingMidfielder),
                    ("RightMidfielder", P::RightMidfielder),
                    ("LeftMidfielder", P::LeftMidfielder),
                    ("RightWinger", P::RightWinger),
                    ("LeftWinger", P::LeftWinger),
                    ("Striker", P::Striker),
                ]
            ),
            |value| value.stored().to_string(),
            parse_position,
        );
    }

    /// Pins the stored name of every footedness.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn footedness_is_stored_by_name() {
        use Footedness as F;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                F::Left; [("Left", F::Left), ("Right", F::Right), ("Both", F::Both)]
            ),
            |value| value.stored().to_string(),
            parse_footedness,
        );
    }

    /// Pins the stored name of every squad role.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn squad_roles_are_stored_by_name() {
        use SquadRole as R;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                R::Senior; [("Senior", R::Senior), ("Youth", R::Youth)]
            ),
            |value| value.stored().to_string(),
            parse_squad_role,
        );
    }

    /// Pins the stored name of every individual training focus.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn player_training_focuses_are_stored_by_name() {
        use TrainingFocus as F;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                F::Physical; [
                    ("Physical", F::Physical),
                    ("Technical", F::Technical),
                    ("Tactical", F::Tactical),
                    ("Defending", F::Defending),
                    ("Attacking", F::Attacking),
                    ("Recovery", F::Recovery),
                ]
            ),
            |value| value.stored().to_string(),
            |stored: &str| {
                parse_training_focus(stored)
                    .unwrap_or_else(|| panic!("{stored:?} does not load back"))
            },
        );
    }

    fn test_db() -> GameDatabase {
        GameDatabase::open_in_memory().unwrap()
    }

    fn sample_player(id: &str, team_id: Option<&str>) -> Player {
        let mut p = Player::new(
            id.to_string(),
            "J. Smith".to_string(),
            "John Smith".to_string(),
            "2000-01-15".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            PlayerAttributes {
                pace: 70,
                stamina: 75,
                strength: 65,
                agility: 72,
                passing: 80,
                shooting: 60,
                tackling: 55,
                dribbling: 68,
                defending: 50,
                positioning: 65,
                vision: 78,
                decisions: 70,
                composure: 60,
                aggression: 55,
                teamwork: 80,
                leadership: 45,
                handling: 20,
                reflexes: 25,
                aerial: 40,
            },
        );
        p.team_id = team_id.map(|s| s.to_string());
        p.stage_wage(5000);
        p.market_value = 500_000;
        p
    }

    #[test]
    fn test_upsert_and_load_player() {
        let db = test_db();
        let player = sample_player("p-001", Some("team-001"));

        upsert_player(db.conn(), &player).unwrap();
        let all = load_all_players(db.conn()).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "p-001");
        assert_eq!(all[0].full_name, "John Smith");
        assert_eq!(all[0].position, Position::Midfielder);
        assert_eq!(all[0].team_id, Some("team-001".to_string()));
        assert_eq!(all[0].wage(), 5000);
        assert_eq!(all[0].market_value, 500_000);
        assert_eq!(all[0].football_nation, "GB");
        assert_eq!(all[0].birth_country, None);
    }

    // Pins the contract of the `INSERT ... ON CONFLICT(id) DO UPDATE SET ...`
    // upsert: every column listed in the SET clause must actually overwrite
    // the previously stored value on a second save with the same id. If a
    // future field is added to `Player` and the SET clause is not updated to
    // match, this test starts failing because the stored row keeps stale data
    // on subsequent saves.
    #[test]
    fn test_upsert_player_with_same_id_overwrites_all_fields() {
        let db = test_db();
        let mut player = sample_player("p-mutating", Some("team-1"));
        player.jersey_number = Some(10);
        player.condition = 80;
        player.morale = 70;
        upsert_player(db.conn(), &player).unwrap();

        player.team_id = Some("team-2".to_string());
        player.jersey_number = Some(7);
        player.condition = 50;
        player.morale = 40;
        player.stage_wage(12_000);
        player.market_value = 1_200_000;
        player.transfer_listed = true;
        player.loan_listed = true;
        player.position = Position::Striker;
        player.natural_position = Position::Forward;
        player.ovr = 88;
        player.potential = 95;
        player.stage_contract_end(Some("2030-06-30".to_string()));
        upsert_player(db.conn(), &player).unwrap();

        let all = load_all_players(db.conn()).unwrap();
        assert_eq!(all.len(), 1, "same id must update in place, not duplicate");
        let stored = &all[0];
        assert_eq!(stored.team_id.as_deref(), Some("team-2"));
        assert_eq!(stored.jersey_number, Some(7));
        assert_eq!(stored.condition, 50);
        assert_eq!(stored.morale, 40);
        assert_eq!(stored.wage(), 12_000);
        assert_eq!(stored.market_value, 1_200_000);
        assert!(stored.transfer_listed);
        assert!(stored.loan_listed);
        assert_eq!(stored.position, Position::Striker);
        assert_eq!(stored.natural_position, Position::Forward);
        assert_eq!(stored.ovr, 88);
        assert_eq!(stored.potential, 95);
        assert_eq!(stored.contract_end(), Some("2030-06-30"));
    }

    /// A contract has a start as well as an end, and the start must survive a save.
    ///
    /// Written through serde rather than field access on purpose: before
    /// `contract_start` exists the unknown key is dropped on the way in and the
    /// round trip fails on behaviour, which is the red this needs. A test that
    /// named the field would merely fail to compile, and a tree that does not
    /// build has not demonstrated anything about persistence.
    #[test]
    fn test_player_contract_start_roundtrip() {
        let db = test_db();
        let mut value = serde_json::to_value(sample_player("p-cs", Some("team-1"))).unwrap();
        value["contract_start"] = serde_json::json!("2019-07-01");
        let player: Player = serde_json::from_value(value).unwrap();

        upsert_player(db.conn(), &player).unwrap();

        let stored = &load_all_players(db.conn()).unwrap()[0];
        assert_eq!(
            serde_json::to_value(stored).unwrap()["contract_start"],
            serde_json::json!("2019-07-01"),
            "an authored contract start must survive the repository round trip"
        );
    }

    /// The second write is a separate site from the first.
    ///
    /// `upsert_player` inserts with an `ON CONFLICT DO UPDATE SET` block that
    /// lists every column by hand, so a field can be inserted correctly and then
    /// silently dropped on every later save. The round-trip test above only ever
    /// inserts, so it passes against that bug. This one reads the column back with
    /// raw SQL after a second upsert, which is the only thing that catches it.
    #[test]
    fn test_player_contract_start_survives_a_second_write() {
        let db = test_db();
        let mut value = serde_json::to_value(sample_player("p-cs2", Some("team-1"))).unwrap();
        value["contract_start"] = serde_json::json!("2019-07-01");
        let player: Player = serde_json::from_value(value).unwrap();
        upsert_player(db.conn(), &player).unwrap();

        let mut moved = serde_json::to_value(&player).unwrap();
        moved["contract_start"] = serde_json::json!("2024-01-15");
        let renewed: Player = serde_json::from_value(moved).unwrap();
        upsert_player(db.conn(), &renewed).unwrap();

        let stored: Option<String> = db
            .conn()
            .query_row(
                "SELECT contract_start FROM players WHERE id = ?1",
                ["p-cs2"],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            stored.as_deref(),
            Some("2024-01-15"),
            "a renewed contract start must overwrite the stored one, not leave it stale"
        );
    }

    /// A save from before the ledger has a contract in its columns and no entry. The
    /// flat fields are derived from the ledger now, so without an entry that player
    /// would load as a free agent and expire on the first day.
    #[test]
    fn test_legacy_row_gets_one_legacy_contract_entry_on_load() {
        let db = test_db();
        let mut player = sample_player("p-legacy", Some("team-1"));
        player.stage_contract_end(Some("2029-06-30".to_string()));
        player.stage_wage(6_500);
        assert!(player.movement_history.is_empty());
        upsert_player(db.conn(), &player).unwrap();

        let stored = load_all_players(db.conn()).unwrap().remove(0);

        assert_eq!(stored.movement_history.len(), 1);
        let record = stored.movement_history[0]
            .contract
            .as_ref()
            .expect("the legacy contract is in the ledger");
        assert_eq!(
            record.source,
            domain::contract_ledger::ContractSource::LegacyMigrated
        );
        assert_eq!(
            record.start, None,
            "a start nobody recorded is not invented"
        );
        assert_eq!(stored.contract_start(), None);
        assert_eq!(stored.contract_end(), Some("2029-06-30"));
        assert_eq!(stored.wage(), 6_500);
    }

    /// Loading, saving and loading again must not stack a second legacy entry.
    #[test]
    fn test_legacy_contract_entry_is_not_duplicated_by_a_second_load() {
        let db = test_db();
        let mut player = sample_player("p-legacy2", Some("team-1"));
        player.stage_contract_end(Some("2029-06-30".to_string()));
        player.stage_wage(6_500);
        upsert_player(db.conn(), &player).unwrap();

        let first = load_all_players(db.conn()).unwrap().remove(0);
        upsert_player(db.conn(), &first).unwrap();
        let second = load_all_players(db.conn()).unwrap().remove(0);

        assert_eq!(second.movement_history.len(), 1);
    }

    #[test]
    fn test_a_player_with_no_contract_gets_no_legacy_entry() {
        let db = test_db();
        let mut free_agent = sample_player("p-free", None);
        free_agent.stage_wage(0);
        free_agent.stage_contract_end(None);
        upsert_player(db.conn(), &free_agent).unwrap();

        let stored = load_all_players(db.conn()).unwrap().remove(0);

        assert!(stored.movement_history.is_empty());
    }

    /// Read back with raw SQL after a second write, for the same reason as the
    /// contract-start test above: the ledger is one JSON column that the
    /// `ON CONFLICT DO UPDATE` block must overwrite on every save.
    #[test]
    fn test_contract_entries_survive_a_second_write() {
        use domain::contract_ledger::{ContractRecord, ContractSource};
        let db = test_db();
        let mut player = sample_player("p-ledger", Some("team-1"));
        let record = |start: &str, end: &str, wage: u32, source| ContractRecord {
            start: Some(start.to_string()),
            end: Some(end.to_string()),
            weekly_wage: wage,
            source,
        };
        player
            .record_movement(PlayerMovementEntry {
                contract: Some(record(
                    "2024-07-01",
                    "2026-06-30",
                    4_000,
                    ContractSource::Initial,
                )),
                ..PlayerMovementEntry::new("2024-07-01", PlayerMovementKind::InitialContract)
            })
            .unwrap();
        upsert_player(db.conn(), &player).unwrap();
        player
            .record_movement(PlayerMovementEntry {
                contract: Some(record(
                    "2026-01-10",
                    "2029-06-30",
                    9_000,
                    ContractSource::Renewal,
                )),
                ..PlayerMovementEntry::new("2026-01-10", PlayerMovementKind::Renewal)
            })
            .unwrap();
        upsert_player(db.conn(), &player).unwrap();

        let json: String = db
            .conn()
            .query_row(
                "SELECT movement_history FROM players WHERE id = ?1",
                ["p-ledger"],
                |row| row.get(0),
            )
            .unwrap();
        assert!(json.contains("\"weekly_wage\":4000"), "{json}");
        assert!(json.contains("\"weekly_wage\":9000"), "{json}");
        let stored = load_all_players(db.conn()).unwrap().remove(0);
        assert_eq!(stored.wage(), 9_000);
        assert_eq!(stored.movement_history.len(), 2);
    }

    /// The columns are a copy for anything that reads the .db directly, and they are
    /// written from the contract the ledger says is current.
    #[test]
    fn test_contract_columns_hold_the_latest_ledger_contract() {
        use domain::contract_ledger::{ContractRecord, ContractSource};
        let db = test_db();
        let mut player = sample_player("p-cols", Some("team-1"));
        player
            .record_movement(PlayerMovementEntry {
                contract: Some(ContractRecord {
                    start: Some("2026-01-10".to_string()),
                    end: Some("2029-06-30".to_string()),
                    weekly_wage: 9_000,
                    source: ContractSource::Renewal,
                }),
                ..PlayerMovementEntry::new("2026-01-10", PlayerMovementKind::Renewal)
            })
            .unwrap();
        upsert_player(db.conn(), &player).unwrap();

        let (start, end, wage): (Option<String>, Option<String>, i64) = db
            .conn()
            .query_row(
                "SELECT contract_start, contract_end, wage FROM players WHERE id = ?1",
                ["p-cols"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(start.as_deref(), Some("2026-01-10"));
        assert_eq!(end.as_deref(), Some("2029-06-30"));
        assert_eq!(wage, 9_000);
    }

    /// A save written before contracts had a start keeps `None`, and `None` is not
    /// "expired" — it is "we do not know". Fabricating a start here would invent
    /// employment history for every player in every existing career.
    #[test]
    fn test_player_contract_start_absent_stays_none() {
        let db = test_db();
        let player = sample_player("p-cs3", Some("team-1"));
        upsert_player(db.conn(), &player).unwrap();

        let stored = &load_all_players(db.conn()).unwrap()[0];
        assert_eq!(
            serde_json::to_value(stored).unwrap()["contract_start"],
            serde_json::Value::Null,
            "an unset contract start must round-trip as unset"
        );
    }

    #[test]
    fn test_player_football_identity_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-eng", Some("team-001"));
        player.nationality = "English".to_string();
        player.football_nation = "ENG".to_string();
        player.birth_country = Some("ENG".to_string());

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].football_nation, "ENG");
        assert_eq!(loaded[0].birth_country, Some("ENG".to_string()));
    }

    #[test]
    fn test_player_media_face_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-media", Some("team-001"));
        player.media.face = Some("/assets/worlds/test-world/players/p-media.png".to_string());

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded
            .iter()
            .find(|candidate| candidate.id == "p-media")
            .expect("stored player should exist");

        assert_eq!(
            stored.media.face.as_deref(),
            Some("/assets/worlds/test-world/players/p-media.png")
        );
    }

    #[test]
    fn test_player_squad_role_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-youth", Some("team-001"));
        player.squad_role = SquadRole::Youth;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].squad_role, SquadRole::Youth);
    }

    #[test]
    fn test_player_ovr_potential_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-rated", Some("team-001"));
        player.ovr = 78;
        player.potential = 85;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded
            .iter()
            .find(|candidate| candidate.id == "p-rated")
            .expect("stored player should exist");

        assert_eq!(stored.ovr, 78);
        assert_eq!(stored.potential, 85);
    }

    /// Offers ride in JSON blob columns, so a field added inside one needs no migration — but
    /// only a round trip through SQLite proves it, and both offer types carry the field.
    #[test]
    fn test_closed_offer_dates_survive_a_round_trip() {
        let db = test_db();
        let mut player = sample_player("p-closed", Some("team-a"));
        player.transfer_offers.push(TransferOffer {
            id: "transfer-offer-1".to_string(),
            from_team_id: "team-b".to_string(),
            fee: 2_000_000,
            wage_offered: 0,
            last_manager_fee: None,
            negotiation_round: 1,
            suggested_counter_fee: None,
            status: TransferOfferStatus::Rejected,
            date: "2026-08-01".to_string(),
            registration_date: None,
            closed_on: Some("2026-08-14".to_string()),
            registration_failure_reason: None,
            club_mood: Some(ClubMood {
                mood: NegotiationMood::Guarded,
                tension: 61,
                patience: 23,
            }),
        });
        player.loan_offers.push(LoanOffer {
            id: "loan-offer-closed".to_string(),
            from_team_id: "team-b".to_string(),
            parent_team_id: "team-a".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 50,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: LoanOfferStatus::Withdrawn,
            date: "2026-08-02".to_string(),
            closed_on: Some("2026-08-16".to_string()),
        });

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded
            .iter()
            .find(|candidate| candidate.id == "p-closed")
            .expect("stored player should exist");

        // Arrival and closure are distinct dates and both have to survive.
        assert_eq!(stored.transfer_offers[0].date, "2026-08-01");
        assert_eq!(
            stored.transfer_offers[0].closed_on.as_deref(),
            Some("2026-08-14")
        );
        assert_eq!(
            stored.transfer_offers[0].club_mood,
            Some(ClubMood {
                mood: NegotiationMood::Guarded,
                tension: 61,
                patience: 23,
            })
        );
        assert_eq!(stored.loan_offers[0].date, "2026-08-02");
        assert_eq!(
            stored.loan_offers[0].closed_on.as_deref(),
            Some("2026-08-16")
        );
    }

    #[test]
    fn test_player_loan_state_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-loan", Some("team-loan"));
        player.loan_offers.push(LoanOffer {
            id: "loan-offer-1".to_string(),
            from_team_id: "team-loan".to_string(),
            parent_team_id: "team-parent".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: Some(1_250_000),
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: LoanOfferStatus::Accepted,
            date: "2026-08-01".to_string(),
            closed_on: None,
        });
        player.active_loan = Some(ActiveLoan {
            parent_team_id: "team-parent".to_string(),
            loan_team_id: "team-loan".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: Some(1_250_000),
            loan_start_minutes: 120,
            loan_start_appearances: 2,
            development_reported_minutes: 360,
            development_reported_appearances: 4,
        });

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded
            .iter()
            .find(|candidate| candidate.id == "p-loan")
            .expect("stored player should exist");

        assert_eq!(stored.loan_offers.len(), 1);
        assert_eq!(stored.loan_offers[0].status, LoanOfferStatus::Accepted);
        assert_eq!(stored.loan_offers[0].buy_option_fee, Some(1_250_000));
        assert!(
            stored.loan_offers[0].closed_on.is_none(),
            "a live agreement carries no closure date"
        );
        assert_eq!(
            stored
                .active_loan
                .as_ref()
                .map(|loan| loan.parent_team_id.as_str()),
            Some("team-parent")
        );
        assert_eq!(
            stored
                .active_loan
                .as_ref()
                .and_then(|loan| loan.buy_option_fee),
            Some(1_250_000)
        );
        assert_eq!(
            stored
                .active_loan
                .as_ref()
                .map(|loan| loan.loan_start_minutes),
            Some(120)
        );
        assert_eq!(
            stored
                .active_loan
                .as_ref()
                .map(|loan| loan.loan_start_appearances),
            Some(2)
        );
        assert_eq!(
            stored
                .active_loan
                .as_ref()
                .map(|loan| loan.development_reported_minutes),
            Some(360)
        );
        assert_eq!(
            stored
                .active_loan
                .as_ref()
                .map(|loan| loan.development_reported_appearances),
            Some(4)
        );
    }

    /// Given a voided registration with a non-default reason, when saved to SQLite and loaded,
    /// then the reason and closure date survive inside the existing offers JSON.
    #[test]
    fn a_failed_registration_reason_survives_sqlite_save_and_load() {
        let db = test_db();
        let mut player = sample_player("p-registration-failed", Some("team-a"));
        player.transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id":"failed-offer", "from_team_id":"team-b", "fee":800_000,
                "wage_offered":0, "status":"Withdrawn", "date":"2026-06-01",
                "registration_date":"2026-07-02", "closed_on":"2026-07-02",
                "registration_failure_reason":"InsufficientFunds"
            }))
            .unwrap(),
        );
        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();
        let offer = &stored.transfer_offers[0];
        assert_eq!(
            serde_json::to_value(offer).unwrap()["registration_failure_reason"],
            "InsufficientFunds"
        );
        assert_eq!(offer.closed_on.as_deref(), Some("2026-07-02"));
    }

    /// Given a player part-way through a stint at a new club, with a closed stint at his old one
    /// When he is saved to SQLite and read back by a fresh load of the table
    /// Then the closed stint and the totals he arrived with are both still there: the rollover
    ///      credits each club from them, so a save in the middle of a season must keep them.
    #[test]
    fn a_player_midway_through_a_stint_keeps_his_stints_through_sqlite() {
        let db = test_db();
        let mut player = sample_player("p-stints", Some("team-b"));
        player.stats.appearances = 12;
        player.stats.goals = 8;
        player.stats.assists = 4;
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team-a".to_string()),
                from_team_name: Some("Alpha FC".to_string()),
                to_team_id: Some("team-b".to_string()),
                to_team_name: Some("Beta FC".to_string()),
                ..PlayerMovementEntry::new("2026-01-12", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        player.stats.appearances = 18;
        player.stats.goals = 11;
        assert_eq!(
            player.season_stints.closed.len(),
            1,
            "the stint is closed before saving"
        );

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();

        assert_eq!(stored.season_stints, player.season_stints);
        assert_eq!(stored.season_stints.stats_at_arrival.appearances, 12);
        assert_eq!(stored.season_stints.closed[0].team_id, "team-a");
    }

    /// Given a player who left a club after 900 minutes with 8 matches rated at an average of 6.5
    /// When he is saved to SQLite and read back by a fresh load of the table
    /// Then the closed stint and the totals he arrived with keep their minutes and ratings: the
    ///      rollover builds each club's snapshot from them
    #[test]
    fn a_stint_keeps_its_minutes_and_ratings_through_sqlite() {
        let db = test_db();
        let mut player = sample_player("p-stint-minutes", Some("team-b"));
        player.stats.appearances = 10;
        player.stats.minutes_played = 900;
        player.stats.rated_appearances = 8;
        player.stats.avg_rating = 6.5;
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team-a".to_string()),
                from_team_name: Some("Alpha FC".to_string()),
                to_team_id: Some("team-b".to_string()),
                to_team_name: Some("Beta FC".to_string()),
                ..PlayerMovementEntry::new("2026-01-12", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();

        let closed = &stored.season_stints.closed[0].tally;
        assert_eq!(
            (
                closed.minutes,
                closed.rated_appearances,
                closed.rating_milli
            ),
            (Some(900), 8, 52_000)
        );
        assert_eq!(stored.season_stints.stats_at_arrival.minutes, Some(900));
        assert_eq!(stored.season_stints, player.season_stints);
    }

    /// Given a player already saved, who then moves and is saved again under the same id
    /// When he is read back, and then saved once more with his stints cleared (a new season)
    /// Then the update path writes the stints each time: first the closed stint, then none.
    #[test]
    fn saving_a_player_again_updates_his_stints() {
        let db = test_db();
        let mut player = sample_player("p-resave", Some("team-b"));
        player.stats.appearances = 12;
        upsert_player(db.conn(), &player).unwrap();
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team-a".to_string()),
                from_team_name: Some("Alpha FC".to_string()),
                to_team_id: Some("team-b".to_string()),
                to_team_name: Some("Beta FC".to_string()),
                ..PlayerMovementEntry::new("2026-01-12", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();
        assert_eq!(stored.season_stints, player.season_stints);
        assert_eq!(stored.season_stints.closed.len(), 1);

        player.season_stints = Default::default();
        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();
        assert_eq!(
            stored.season_stints,
            domain::career_stints::SeasonStints::default()
        );
    }

    /// Given a player row written before the `season_stints` column held anything (NULL)
    /// When it is loaded
    /// Then he has no stints, so his season goes whole to the club that holds him, as it did.
    #[test]
    fn a_row_written_before_season_stints_loads_with_none() {
        let db = test_db();
        let player = sample_player("p-old-row", Some("team-a"));
        upsert_player(db.conn(), &player).unwrap();
        db.conn()
            .execute(
                "UPDATE players SET season_stints = NULL WHERE id = 'p-old-row'",
                [],
            )
            .unwrap();

        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();

        assert_eq!(
            stored.season_stints,
            domain::career_stints::SeasonStints::default()
        );
    }

    /// Given a marked player and an unmarked one, both saved
    /// When the players table is read, and one of them is saved again the other way round
    /// Then each row says who is marked, and so do both queries that load players
    #[test]
    fn the_mark_survives_a_save() {
        let db = test_db();
        let mut authored = sample_player("p-authored", Some("team-a"));
        authored.protected_from_leaving = true;
        let mut generated = sample_player("p-generated", Some("team-a"));
        generated.protected_from_leaving = false;
        let marks = |conn: &Connection| {
            let rows: Vec<(String, i64)> = conn
                .prepare("SELECT id, protected_from_leaving FROM players ORDER BY id")
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            for loaded in [
                load_all_players(conn).unwrap(),
                load_players_by_team(conn, "team-a").unwrap(),
            ] {
                for (id, mark) in &rows {
                    let player = loaded.iter().find(|player| player.id == *id).unwrap();
                    assert_eq!(player.protected_from_leaving, *mark == 1, "{id}");
                }
            }
            rows.into_iter().map(|(_, mark)| mark).collect::<Vec<_>>()
        };

        upsert_players(db.conn(), &[&authored, &generated]).unwrap();
        assert_eq!(marks(db.conn()), [1, 0]);

        authored.protected_from_leaving = false;
        upsert_player(db.conn(), &authored).unwrap();
        assert_eq!(marks(db.conn()), [0, 0]);
    }

    /// Given a free agent who never had a club, waiting since 1 July 2026
    /// When he is saved, and saved again with the day taken away
    /// Then the row holds the day, and then none
    #[test]
    fn the_day_a_free_agent_waits_from_survives_sqlite() {
        let db = test_db();
        let mut agent = sample_player("p-free", None);
        agent.free_since = Some("2026-07-01".to_string());
        let stored = |conn: &Connection| -> Option<String> {
            let row: Option<String> = conn
                .query_row("SELECT free_since FROM players", [], |row| row.get(0))
                .unwrap();
            assert_eq!(load_all_players(conn).unwrap()[0].free_since, row);
            row
        };

        upsert_player(db.conn(), &agent).unwrap();
        assert_eq!(stored(db.conn()).as_deref(), Some("2026-07-01"));

        agent.free_since = None;
        upsert_player(db.conn(), &agent).unwrap();
        assert_eq!(stored(db.conn()), None);
    }

    /// The authored value the players table holds for `id`, read from the row by both queries that
    /// load players.
    fn stored_authored_value(conn: &Connection, id: &str) -> Option<AuthoredValue> {
        let find = |players: Vec<Player>| {
            players
                .into_iter()
                .find(|player| player.id == id)
                .unwrap()
                .authored_value
        };
        let from_all = find(load_all_players(conn).unwrap());
        let from_team = find(load_players_by_team(conn, "team-a").unwrap());
        assert_eq!(from_all, from_team);
        from_all
    }

    /// Given a player an author priced at 100,000,000, worth 5,301,600 when the career opened
    /// When he is saved to SQLite and the players table is read back
    /// Then both figures are there: the price is measured from the second for the whole career
    #[test]
    fn an_authored_value_survives_sqlite() {
        let db = test_db();
        let mut player = sample_player("p-authored", Some("team-a"));
        let authored = AuthoredValue {
            value: 100_000_000,
            worth_at_start: 5_301_600,
        };
        player.authored_value = Some(authored);

        upsert_player(db.conn(), &player).unwrap();

        assert_eq!(
            stored_authored_value(db.conn(), "p-authored"),
            Some(authored)
        );
    }

    /// Given a player saved before his authored value was known
    /// When he is saved again with one
    /// Then the row holds it: the update writes it as the insert does
    #[test]
    fn saving_a_player_again_updates_his_authored_value() {
        let db = test_db();
        let mut player = sample_player("p-authored", Some("team-a"));
        upsert_player(db.conn(), &player).unwrap();
        assert_eq!(stored_authored_value(db.conn(), "p-authored"), None);
        let authored = AuthoredValue {
            value: 7,
            worth_at_start: 3,
        };
        player.authored_value = Some(authored);

        upsert_player(db.conn(), &player).unwrap();

        assert_eq!(
            stored_authored_value(db.conn(), "p-authored"),
            Some(authored)
        );
    }

    /// Given a player with a closed stint and a stint in progress that carry days, and a past
    ///       season's career rows that carry theirs (`from`, `until`, `season_began_on`)
    /// When he is saved to SQLite and read back by a fresh load of the table
    /// Then every day is there: both are JSON columns, so the days travel with them and no column
    ///      or migration is needed (#1402). A characterisation of that boundary.
    #[test]
    fn the_days_of_stints_and_career_rows_survive_sqlite() {
        let db = test_db();
        let mut player = sample_player("p-days", Some("team-b"));
        player.stats.appearances = 12;
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team-a".to_string()),
                from_team_name: Some("Alpha FC".to_string()),
                to_team_id: Some("team-b".to_string()),
                to_team_name: Some("Beta FC".to_string()),
                ..PlayerMovementEntry::new("2026-01-12", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        // A second move, after eight appearances at the club he arrived at on 12 January: that
        // stint is closed with both days, the arrival's `since` being the one it began from.
        player.stats.appearances = 20;
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team-b".to_string()),
                from_team_name: Some("Beta FC".to_string()),
                to_team_id: Some("team-c".to_string()),
                to_team_name: Some("Gamma FC".to_string()),
                ..PlayerMovementEntry::new("2026-03-01", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        player.career.push(domain::player::CareerEntry {
            season: 2025,
            team_id: "team-a".to_string(),
            team_name: "Alpha FC".to_string(),
            appearances: 20,
            goals: 5,
            assists: 3,
            from: Some("2025-09-01".to_string()),
            until: Some("2026-01-05".to_string()),
            season_began_on: Some("2025-07-01".to_string()),
            ovr: Some(71),
            potential: Some(84),
            minutes: Some(1620),
            average_rating: Some(7.25),
        });

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();

        assert_eq!(stored.career, player.career);
        // The snapshot of a season, each figure not its default, comes back as saved.
        assert_eq!(
            (
                stored.career[0].ovr,
                stored.career[0].potential,
                stored.career[0].minutes,
                stored.career[0].average_rating
            ),
            (Some(71), Some(84), Some(1620), Some(7.25))
        );
        assert_eq!(stored.career[0].from.as_deref(), Some("2025-09-01"));
        assert_eq!(stored.career[0].until.as_deref(), Some("2026-01-05"));
        assert_eq!(
            stored.career[0].season_began_on.as_deref(),
            Some("2025-07-01")
        );
        assert_eq!(stored.season_stints, player.season_stints);
        assert_eq!(stored.season_stints.since.as_deref(), Some("2026-03-01"));
        let closed = &stored.season_stints.closed;
        assert_eq!(closed.len(), 2);
        assert_eq!(
            (closed[0].from.as_deref(), closed[0].until.as_deref()),
            (None, Some("2026-01-12"))
        );
        assert_eq!(
            (closed[1].from.as_deref(), closed[1].until.as_deref()),
            (Some("2026-01-12"), Some("2026-03-01"))
        );
    }

    /// Given rows written before the days existed: a career row and a season's stints with none
    /// When they are loaded
    /// Then every day is `None`, and the figures are as they were: the placing falls back to the
    ///      order of his visits for such a row.
    #[test]
    fn career_rows_and_stints_written_before_the_days_load_with_none() {
        let db = test_db();
        let player = sample_player("p-old-days", Some("team-a"));
        upsert_player(db.conn(), &player).unwrap();
        db.conn()
            .execute(
                "UPDATE players SET career = ?1, season_stints = ?2 WHERE id = 'p-old-days'",
                [
                    r#"[{"season":2025,"team_id":"team-a","team_name":"Alpha FC","appearances":3,"goals":1,"assists":0}]"#,
                    r#"{"stats_at_arrival":{"appearances":2},"closed":[{"team_id":"team-a","team_name":"Alpha FC","tally":{"appearances":2}}]}"#,
                ],
            )
            .unwrap();

        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded.iter().find(|stored| stored.id == player.id).unwrap();

        assert_eq!(stored.career.len(), 1);
        assert_eq!(stored.career[0].appearances, 3);
        assert_eq!(
            (
                &stored.career[0].from,
                &stored.career[0].until,
                &stored.career[0].season_began_on
            ),
            (&None, &None, &None)
        );
        assert_eq!(stored.season_stints.closed[0].tally.appearances, 2);
        assert_eq!(
            (
                &stored.season_stints.closed[0].from,
                &stored.season_stints.closed[0].until,
                &stored.season_stints.since
            ),
            (&None, &None, &None)
        );
    }

    /// Given a player whose rows carry no days
    /// When he is saved
    /// Then the stored JSON leaves the days out, so a save does not fill with nulls.
    #[test]
    fn days_that_are_not_there_are_not_stored() {
        let db = test_db();
        let mut player = sample_player("p-no-days", Some("team-a"));
        player.career.push(domain::player::CareerEntry {
            season: 2025,
            team_id: "team-a".to_string(),
            team_name: "Alpha FC".to_string(),
            appearances: 3,
            ..Default::default()
        });

        upsert_player(db.conn(), &player).unwrap();
        let (career, stints): (String, String) = db
            .conn()
            .query_row(
                "SELECT career, season_stints FROM players WHERE id = 'p-no-days'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();

        for text in [career, stints] {
            for day in ["from", "until", "since", "season_began_on"] {
                assert!(!text.contains(day), "{day} is stored in {text}");
            }
        }
    }

    #[test]
    fn test_player_movement_history_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-move", Some("team-002"));
        player
            .record_movement(PlayerMovementEntry {
                date: "2026-08-01".to_string(),
                kind: PlayerMovementKind::PermanentTransfer,
                from_team_id: Some("team-001".to_string()),
                from_team_name: Some("Alpha FC".to_string()),
                to_team_id: Some("team-002".to_string()),
                to_team_name: Some("Beta FC".to_string()),
                fee: Some(1_250_000),
                loan_end_date: None,
                contract: None,
                release_reason: None,
            })
            .unwrap();

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded
            .iter()
            .find(|candidate| candidate.id == "p-move")
            .expect("stored player should exist");

        // The transfer entry comes back untouched; the second is the contract the
        // sample player's columns describe, which a load adds once.
        assert_eq!(stored.movement_history.len(), 2);
        assert_eq!(
            stored.movement_history[1].kind,
            PlayerMovementKind::InitialContract
        );
        assert_eq!(
            stored.movement_history[0].kind,
            PlayerMovementKind::PermanentTransfer
        );
        assert_eq!(
            stored.movement_history[0].from_team_name.as_deref(),
            Some("Alpha FC")
        );
        assert_eq!(stored.movement_history[0].fee, Some(1_250_000));
    }

    #[test]
    fn test_upsert_players_batch() {
        let db = test_db();
        let players = vec![
            sample_player("p-001", Some("team-001")),
            sample_player("p-002", Some("team-001")),
            sample_player("p-003", Some("team-002")),
        ];

        upsert_players(db.conn(), &players).unwrap();
        let all = load_all_players(db.conn()).unwrap();
        assert_eq!(all.len(), 3);
    }

    // Reproduces the squad-eating bug: when a player arrives at a team and is
    // assigned a jersey number that's already taken, the previous holder must
    // not silently disappear. Persistence should refuse the second write loudly,
    // not delete the first row to make room.
    #[test]
    fn test_assigning_taken_jersey_must_not_delete_previous_holder() {
        let db = test_db();

        let mut original = sample_player("p-original", Some("team-dortmund"));
        original.jersey_number = Some(6);
        upsert_player(db.conn(), &original).unwrap();

        let mut newcomer = sample_player("p-newcomer", Some("team-dortmund"));
        newcomer.jersey_number = Some(6);
        let result = upsert_player(db.conn(), &newcomer);

        assert!(
            result.is_err(),
            "second save into an occupied (team, jersey) slot must fail loudly"
        );

        let all = load_all_players(db.conn()).unwrap();
        let ids: std::collections::HashSet<&str> =
            all.iter().map(|player| player.id.as_str()).collect();
        assert!(
            ids.contains("p-original"),
            "original #6 wearer must still exist in the DB"
        );
    }

    fn stored_shirt(conn: &Connection, id: &str) -> (Option<String>, Option<u8>) {
        let player = load_all_players(conn)
            .unwrap()
            .into_iter()
            .find(|player| player.id == id)
            .unwrap_or_else(|| panic!("{id} is missing from the DB"));
        (player.team_id, player.jersey_number)
    }

    /// #498. Given a leaver wearing #16 at club Y and a newcomer wearing #16 at
    /// club X, both saved; when, on the same day, the leaver moves on to Z and
    /// the newcomer arrives at Y keeping #16, and the newcomer comes first in
    /// the roster; then the roster still saves, with each player at his new
    /// club in his own shirt. Memory never holds two #16s at Y. Only a
    /// row-by-row write could, mid-transaction.
    #[test]
    fn a_shirt_handed_from_a_leaver_to_a_newcomer_on_the_same_day_still_saves() {
        let db = test_db();
        let mut newcomer = sample_player("p-newcomer", Some("team-x"));
        newcomer.jersey_number = Some(16);
        let mut leaver = sample_player("p-leaver", Some("team-y"));
        leaver.jersey_number = Some(16);
        upsert_players(db.conn(), &[newcomer.clone(), leaver.clone()]).unwrap();

        newcomer.team_id = Some("team-y".to_string());
        leaver.team_id = Some("team-z".to_string());
        let result = upsert_players(db.conn(), &[newcomer, leaver]);

        assert_eq!(result, Ok(()));
        assert_eq!(
            stored_shirt(db.conn(), "p-newcomer"),
            (Some("team-y".to_string()), Some(16))
        );
        assert_eq!(
            stored_shirt(db.conn(), "p-leaver"),
            (Some("team-z".to_string()), Some(16))
        );
    }

    /// Given two squadmates saved in #6 and #7; when they swap numbers; then the
    /// roster still saves with the numbers swapped. A swap is a cycle, so no
    /// write order alone can save it.
    #[test]
    fn two_squadmates_swapping_shirt_numbers_still_saves() {
        let db = test_db();
        let mut first = sample_player("p-first", Some("team-y"));
        first.jersey_number = Some(6);
        let mut second = sample_player("p-second", Some("team-y"));
        second.jersey_number = Some(7);
        upsert_players(db.conn(), &[first.clone(), second.clone()]).unwrap();

        first.jersey_number = Some(7);
        second.jersey_number = Some(6);
        let result = upsert_players(db.conn(), &[first, second]);

        assert_eq!(result, Ok(()));
        assert_eq!(
            stored_shirt(db.conn(), "p-first"),
            (Some("team-y".to_string()), Some(7))
        );
        assert_eq!(
            stored_shirt(db.conn(), "p-second"),
            (Some("team-y".to_string()), Some(6))
        );
    }

    /// Given two squadmates saved in #6 and #7; when the roster says both wear
    /// #6; then the save still fails loudly rather than letting one row win.
    /// Vacating the shirts of moved players must not weaken the invariant for
    /// a real duplicate.
    #[test]
    fn two_players_claiming_one_shirt_at_one_club_still_fail_to_save() {
        let db = test_db();
        let mut holder = sample_player("p-holder", Some("team-y"));
        holder.jersey_number = Some(6);
        let mut claimant = sample_player("p-claimant", Some("team-y"));
        claimant.jersey_number = Some(7);
        upsert_players(db.conn(), &[holder.clone(), claimant.clone()]).unwrap();

        claimant.jersey_number = Some(6);
        let result = upsert_players(db.conn(), &[claimant, holder]);

        assert_eq!(result, Err(GAME_PERSISTENCE_WRITE_ERROR.to_string()));
    }

    #[test]
    fn test_load_players_by_team() {
        let db = test_db();
        let mut media_player = sample_player("p-001", Some("team-001"));
        media_player.media.face = Some("/assets/worlds/test-world/players/p-001.png".to_string());
        let players = vec![
            media_player,
            sample_player("p-002", Some("team-001")),
            sample_player("p-003", Some("team-002")),
        ];
        upsert_players(db.conn(), &players).unwrap();

        let team1 = load_players_by_team(db.conn(), "team-001").unwrap();
        assert_eq!(team1.len(), 2);
        assert_eq!(
            team1
                .iter()
                .find(|player| player.id == "p-001")
                .unwrap()
                .media
                .face
                .as_deref(),
            Some("/assets/worlds/test-world/players/p-001.png")
        );

        let team2 = load_players_by_team(db.conn(), "team-002").unwrap();
        assert_eq!(team2.len(), 1);
    }

    #[test]
    fn test_player_alternate_positions_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-001", Some("team-001"));
        player.alternate_positions = vec![Position::DefensiveMidfielder, Position::Striker];

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].alternate_positions.len(), 2);
        assert_eq!(
            loaded[0].alternate_positions[0],
            Position::DefensiveMidfielder
        );
        assert_eq!(loaded[0].alternate_positions[1], Position::Striker);
    }

    #[test]
    fn test_player_empty_alternate_positions_roundtrip() {
        let db = test_db();
        let player = sample_player("p-001", None);

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert!(loaded[0].alternate_positions.is_empty());
    }

    #[test]
    fn test_player_attributes_roundtrip() {
        let db = test_db();
        let player = sample_player("p-001", None);

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].attributes.pace, 70);
        assert_eq!(loaded[0].attributes.passing, 80);
        assert_eq!(loaded[0].attributes.vision, 78);
    }

    #[test]
    fn test_player_injury_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-001", None);
        player.injury = Some(Injury {
            name: "Hamstring".to_string(),
            days_remaining: 14,
        });

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert!(loaded[0].injury.is_some());
        let injury = loaded[0].injury.as_ref().unwrap();
        assert_eq!(injury.name, "Hamstring");
        assert_eq!(injury.days_remaining, 14);
    }

    #[test]
    fn test_player_no_injury_roundtrip() {
        let db = test_db();
        let player = sample_player("p-001", None);

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert!(loaded[0].injury.is_none());
    }

    #[test]
    fn test_player_transfer_flags_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-001", None);
        player.transfer_listed = true;
        player.loan_listed = true;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert!(loaded[0].transfer_listed);
        assert!(loaded[0].loan_listed);
    }

    #[test]
    fn test_player_stats_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-001", None);
        player.stats.appearances = 20;
        player.stats.goals = 5;
        player.stats.assists = 8;
        player.stats.shots = 42;
        player.stats.shots_on_target = 21;
        player.stats.passes_completed = 510;
        player.stats.passes_attempted = 612;
        player.stats.tackles_won = 33;
        player.stats.interceptions = 19;
        player.stats.fouls_committed = 14;
        player.stats.avg_rating = 6.9;
        player.stats.rated_appearances = 17;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].stats.appearances, 20);
        assert_eq!(loaded[0].stats.goals, 5);
        assert_eq!(loaded[0].stats.assists, 8);
        assert_eq!(loaded[0].stats.shots, 42);
        assert_eq!(loaded[0].stats.shots_on_target, 21);
        assert_eq!(loaded[0].stats.passes_completed, 510);
        assert_eq!(loaded[0].stats.passes_attempted, 612);
        assert_eq!(loaded[0].stats.tackles_won, 33);
        assert_eq!(loaded[0].stats.interceptions, 19);
        assert_eq!(loaded[0].stats.fouls_committed, 14);
        assert_eq!(loaded[0].stats.avg_rating, 6.9);
        assert_eq!(loaded[0].stats.rated_appearances, 17);
    }

    /// Given distinct league stints, when a player is saved twice and read through a fresh
    /// database connection, then both competitions retain all of their non-default statistics.
    #[test]
    fn league_stints_survive_a_fresh_database_reader() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("league-stints.db");
        let db = GameDatabase::open(&path).unwrap();
        let mut value = serde_json::to_value(sample_player("stints", Some("team-b"))).unwrap();
        let mut first = domain::player::PlayerSeasonStats {
            appearances: 10,
            goals: 10,
            assists: 3,
            clean_sheets: 2,
            rated_appearances: 8,
            avg_rating: 7.5,
            minutes_played: 800,
            ..Default::default()
        };
        let second = domain::player::PlayerSeasonStats {
            appearances: 5,
            goals: 2,
            assists: 1,
            clean_sheets: 0,
            rated_appearances: 4,
            avg_rating: 6.5,
            minutes_played: 400,
            ..Default::default()
        };
        value["league_stats_by_competition"] = serde_json::json!({"a": first, "b": second});
        let player: Player = serde_json::from_value(value.clone()).unwrap();
        upsert_player(db.conn(), &player).unwrap();
        first.goals = 11;
        value["league_stats_by_competition"]["a"] = serde_json::to_value(first).unwrap();
        let player: Player = serde_json::from_value(value.clone()).unwrap();
        upsert_player(db.conn(), &player).unwrap();
        drop(db);

        let reader = GameDatabase::open(&path).unwrap();
        let loaded = load_all_players(reader.conn()).unwrap();
        let loaded_by_team = load_players_by_team(reader.conn(), "team-b").unwrap();
        let expected = &value["league_stats_by_competition"];
        assert_eq!(
            &serde_json::to_value(&loaded[0]).unwrap()["league_stats_by_competition"],
            expected
        );
        assert_eq!(
            &serde_json::to_value(&loaded_by_team[0]).unwrap()["league_stats_by_competition"],
            expected
        );
    }

    /// Given an explicitly saved empty map and stale pre-v066 totals, when a fresh reader
    /// reopens the save, then old totals are not resurrected after a season reset.
    #[test]
    fn an_empty_competition_map_stays_empty_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty-map.db");
        let db = GameDatabase::open(&path).unwrap();
        super::super::competition_repo::replace_competitions(
            db.conn(),
            &[domain::league::League::new(
                "division".into(),
                "Division".into(),
                2025,
                &["club".into()],
            )],
        )
        .unwrap();
        let mut player = sample_player("reset", Some("club"));
        player.stats.goals = 3;
        upsert_player(db.conn(), &player).unwrap();
        db.conn()
            .execute(
                "UPDATE players SET league_stats = '{\"goals\":99}' WHERE id = 'reset'",
                [],
            )
            .unwrap();
        drop(db);

        let reader = GameDatabase::open_save(&path).unwrap();
        let loaded = load_all_players(reader.conn()).unwrap();
        assert_eq!(
            serde_json::to_value(&loaded[0]).unwrap()["league_stats_by_competition"],
            serde_json::json!({})
        );
        assert_eq!(loaded[0].stats.goals, 3);
    }

    /// Given a v065 save with a league and a cup, when it upgrades and a fresh reader loads
    /// the player, then his old league totals belong only to his current club's league.
    #[test]
    fn an_existing_save_moves_league_totals_into_the_clubs_competition() {
        use domain::league::{CompetitionType, League};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v065.db");
        let mut conn = Connection::open(&path).unwrap();
        crate::migrations::all_migrations()
            .to_version(&mut conn, 65)
            .unwrap();
        let mut league = League::new("division-b".into(), "B".into(), 2025, &["club".into()]);
        let mut cup = league.clone();
        cup.id = "cup".into();
        cup.kind = CompetitionType::Cup;
        // The closing table must win over a same-priority opening table that sorts first.
        let fixture = |date: &str| domain::league::Fixture {
            date: date.into(),
            competition: domain::league::FixtureCompetition::League,
            status: domain::league::FixtureStatus::Completed,
            ..Default::default()
        };
        let mut opening = league.clone();
        opening.id = "a-opening".into();
        opening.fixtures = vec![fixture("2025-01-20")];
        league.fixtures = vec![fixture("2025-06-20")];
        // Legacy competitions without participants still identify their clubs in the table.
        league.participant_ids.clear();
        // Written at the v065 schema, as that release's writer did: the repository now also
        // stores a competition logo, a column this save predates.
        for competition in [cup, opening, league] {
            conn.execute(
                "INSERT INTO competitions (id, name, kind, scope, season, participant_ids_json,
                 fixtures_json, standings_json, priority)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    competition.id,
                    competition.name,
                    format!("{:?}", competition.kind),
                    format!("{:?}", competition.scope),
                    competition.season,
                    serde_json::to_string(&competition.participant_ids).unwrap(),
                    serde_json::to_string(&competition.fixtures).unwrap(),
                    serde_json::to_string(&competition.standings).unwrap(),
                    competition.priority,
                ],
            )
            .unwrap();
        }
        let legacy_league_stats = domain::player::PlayerSeasonStats {
            appearances: 12,
            goals: 9,
            clean_sheets: 4,
            rated_appearances: 10,
            avg_rating: 7.3,
            ..Default::default()
        };
        let total_stats = domain::player::PlayerSeasonStats {
            goals: 20,
            ..legacy_league_stats.clone()
        };
        for (id, old_league_stats) in [
            (
                "v065",
                Some(serde_json::to_string(&legacy_league_stats).unwrap()),
            ),
            ("pre-v065", None),
        ] {
            conn.execute(
                "INSERT INTO players (id, match_name, full_name, date_of_birth, nationality,
                 position, attributes, team_id, stats, league_stats)
                 VALUES (?1, 'Player', 'Player', '2000-01-01', 'ENG', 'Forward', ?2, 'club', ?3, ?4)",
                params![id, serde_json::to_string(&sample_player(id, None).attributes).unwrap(),
                    serde_json::to_string(&total_stats).unwrap(), old_league_stats],
            ).unwrap();
        }
        drop(conn);

        let reader = GameDatabase::open(&path).unwrap();
        let players = load_all_players(reader.conn()).unwrap();
        for (id, expected) in [("v065", legacy_league_stats), ("pre-v065", total_stats)] {
            let player = players.iter().find(|p| p.id == id).unwrap();
            assert_eq!(
                serde_json::to_value(player).unwrap()["league_stats_by_competition"],
                serde_json::json!({"division-b": expected})
            );
        }
        assert_eq!(
            reader.schema_version().unwrap(),
            crate::migrations::MIGRATION_COUNT as i64
        );
    }

    /// Given a player's JSON from before competition stats existed, when it loads,
    /// then the absent field defaults to an empty map.
    #[test]
    fn old_player_json_defaults_to_no_competition_stints() {
        let mut value = serde_json::to_value(sample_player("old-json", None)).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("league_stats_by_competition");
        let player: Player = serde_json::from_value(value).unwrap();
        assert_eq!(
            serde_json::to_value(player).unwrap()["league_stats_by_competition"],
            serde_json::json!({})
        );
    }

    #[test]
    fn test_legacy_player_stats_defaults_new_fields() {
        let db = test_db();
        let player = sample_player("p-legacy", None);

        upsert_player(db.conn(), &player).unwrap();
        db.conn()
            .execute(
                "UPDATE players SET stats = ?1 WHERE id = ?2",
                params![
                    r#"{"appearances":12,"goals":4,"assists":6,"minutes_played":900}"#,
                    "p-legacy"
                ],
            )
            .unwrap();

        let loaded = load_all_players(db.conn()).unwrap();
        let loaded_player = loaded
            .iter()
            .find(|candidate| candidate.id == "p-legacy")
            .unwrap();

        assert_eq!(loaded_player.stats.appearances, 12);
        assert_eq!(loaded_player.stats.goals, 4);
        assert_eq!(loaded_player.stats.assists, 6);
        assert_eq!(loaded_player.stats.minutes_played, 900);
        assert_eq!(loaded_player.stats.shots, 0);
        assert_eq!(loaded_player.stats.shots_on_target, 0);
        assert_eq!(loaded_player.stats.passes_completed, 0);
        assert_eq!(loaded_player.stats.passes_attempted, 0);
        assert_eq!(loaded_player.stats.tackles_won, 0);
        assert_eq!(loaded_player.stats.interceptions, 0);
        assert_eq!(loaded_player.stats.fouls_committed, 0);
    }

    #[test]
    fn test_player_morale_core_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-001", Some("team-001"));
        player.morale_core = PlayerMoraleCore {
            manager_trust: 63,
            unresolved_issue: Some(PlayerIssue {
                category: PlayerIssueCategory::PlayingTime,
                severity: 55,
            }),
            recent_treatment: None,
            pending_promise: None,
            talk_cooldown_until: None,
            renewal_state: None,
        };

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].morale_core.manager_trust, 63);
        assert_eq!(
            loaded[0]
                .morale_core
                .unresolved_issue
                .as_ref()
                .map(|issue| &issue.category),
            Some(&PlayerIssueCategory::PlayingTime)
        );
    }

    #[test]
    fn test_player_granular_identity_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-identity", Some("team-001"));
        player.natural_position = Position::LeftBack;
        player.alternate_positions = vec![Position::LeftWingBack, Position::CenterBack];
        player.footedness = Footedness::Left;
        player.weak_foot = 3;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(loaded[0].natural_position, Position::LeftBack);
        assert_eq!(
            loaded[0].alternate_positions,
            vec![Position::LeftWingBack, Position::CenterBack]
        );
        assert_eq!(loaded[0].footedness, Footedness::Left);
        assert_eq!(loaded[0].weak_foot, 3);
    }

    #[test]
    fn test_player_fitness_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-001", None);
        player.fitness = 88;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();

        assert_eq!(
            loaded[0].fitness, 88,
            "Fitness should round-trip through DB"
        );
    }

    #[test]
    fn test_player_fitness_default_on_new() {
        let db = test_db();
        let player = sample_player("p-001", None);
        assert_eq!(
            player.fitness, 75,
            "New player should start with fitness=75"
        );

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        assert_eq!(loaded[0].fitness, 75);
    }

    #[test]
    fn test_player_retired_roundtrip() {
        let db = test_db();
        let mut player = sample_player("p-retired", None);
        player.retired = true;

        upsert_player(db.conn(), &player).unwrap();
        let loaded = load_all_players(db.conn()).unwrap();
        let stored = loaded
            .iter()
            .find(|candidate| candidate.id == "p-retired")
            .expect("stored player should exist");

        assert!(stored.retired);
    }

    #[test]
    fn test_upsert_player_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();
        let player = sample_player("p-001", None);

        let result = upsert_player(&conn, &player);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_WRITE_ERROR);
    }

    #[test]
    fn test_load_players_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();

        let result = load_all_players(&conn);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_LOAD_ERROR);
    }
}
