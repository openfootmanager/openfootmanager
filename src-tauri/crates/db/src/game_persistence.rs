use crate::json_column::{self, Cell};
use domain::board::BoardState;
use domain::date::Moment;
use domain::player::Player;
use domain::stats::StatsState;
use domain::world_history::WorldHistoryArchive;
use rusqlite::Connection;
use std::collections::HashSet;

use ofm_core::clock::GameClock;
use ofm_core::game::{
    BoardObjective, Game, ObjectiveType, PotentialRange, ScoutedPlayer, ScoutingAssignment,
    YouthScoutingAssignment, YouthScoutingObjective, YouthScoutingRegion,
};

use crate::game_database::GameDatabase;
use crate::repositories::{
    archived_message_repo, competition_repo, custom_tactic_repo, edition_archive_repo,
    journal_repo, league_repo, manager_repo, message_repo, meta_repo, national_team_repo,
    news_repo, objective_repo, player_repo, retired_manager_repo, retired_player_repo,
    scouting_repo, staff_repo, stats_repo, team_repo,
};
use crate::stored_enum::{StoredEnum, stored_enum};

pub struct GamePersistenceWriter;

fn game_persistence_write_error() -> String {
    "be.error.gamePersistence.writeFailed".to_string()
}

impl GamePersistenceWriter {
    pub fn write_game(
        db: &GameDatabase,
        game: &Game,
        save_id: &str,
        save_name: &str,
    ) -> Result<(), String> {
        let transaction = db
            .conn()
            .unchecked_transaction()
            .map_err(|_| game_persistence_write_error())?;
        write_game_to_connection(&transaction, game, save_id, save_name)?;
        transaction
            .commit()
            .map_err(|_| game_persistence_write_error())?;
        db.career_written();
        Ok(())
    }

    pub fn write_game_and_stats(
        db: &GameDatabase,
        game: &Game,
        stats: &StatsState,
        save_id: &str,
        save_name: &str,
    ) -> Result<(), String> {
        let transaction = db
            .conn()
            .unchecked_transaction()
            .map_err(|_| game_persistence_write_error())?;
        write_game_to_connection(&transaction, game, save_id, save_name)?;
        stats_repo::persist_stats_state(&transaction, stats)?;
        transaction
            .commit()
            .map_err(|_| game_persistence_write_error())?;
        db.career_written();
        Ok(())
    }

    pub fn write_stats_state(db: &GameDatabase, stats: &StatsState) -> Result<(), String> {
        let transaction = db
            .conn()
            .unchecked_transaction()
            .map_err(|_| game_persistence_write_error())?;
        stats_repo::persist_stats_state(&transaction, stats)?;
        transaction
            .commit()
            .map_err(|_| game_persistence_write_error())?;
        Ok(())
    }
}

fn write_game_to_connection(
    conn: &Connection,
    game: &Game,
    save_id: &str,
    save_name: &str,
) -> Result<(), String> {
    crate::game_database::clear_weak_foot_backfill(conn)
        .map_err(|_| game_persistence_write_error())?;
    let now = crate::metadata_time_now();
    let vacant_team_days_json = serde_json::to_string(&game.vacant_team_days)
        .map_err(|_| game_persistence_write_error())?;
    let world_history_json =
        serde_json::to_string(&game.world_history).map_err(|_| game_persistence_write_error())?;
    let emitted_events_json =
        serde_json::to_string(&game.emitted_events).map_err(|_| game_persistence_write_error())?;
    let board_json =
        serde_json::to_string(&game.board).map_err(|_| game_persistence_write_error())?;
    let world_year_json =
        serde_json::to_string(&game.world_year).map_err(|_| game_persistence_write_error())?;
    let extra_translations_json = serde_json::to_string(&game.extra_translations)
        .map_err(|_| game_persistence_write_error())?;
    let package_lockfile_json = serde_json::to_string(&game.package_lockfile)
        .map_err(|_| game_persistence_write_error())?;
    let manager_id = if game.manager_id.is_empty() {
        game.manager.id.clone()
    } else {
        game.manager_id.clone()
    };
    let mut managers = game.managers.clone();
    if let Some(existing) = managers.iter_mut().find(|manager| manager.id == manager_id) {
        *existing = game.manager.clone();
    } else {
        managers.push(game.manager.clone());
    }

    meta_repo::upsert_meta(
        conn,
        &meta_repo::GameMeta {
            save_id: save_id.to_string(),
            save_name: save_name.to_string(),
            manager_id: manager_id.clone(),
            start_date: game.clock.start_date.to_rfc3339_offset(),
            game_date: game.clock.now().to_rfc3339_offset(),
            created_at: now.clone(),
            last_played_at: now,
            vacant_team_days_json,
            world_history_json,
            emitted_events_json,
            // Same bits, read back the same way in `read_game`.
            seed: game.seed as i64,
            legacy_world_cup_draw: game.legacy_world_cup_draw,
            legacy_tactics_imported: game.legacy_tactics_imported,
            gate_settled_from: game.gate_settled_from.clone(),
            last_season_rollover_on: game.last_season_rollover_on.clone(),
            days_since_last_job_offer: game.days_since_last_job_offer,
            board_json,
            last_season_rollover_journal_len: game.last_season_rollover_journal_len,
            world_year_json,
            available_staff_market_last_activity_date: game
                .available_staff_market_last_activity_date
                .clone(),
            save_format_version: meta_repo::CURRENT_SAVE_FORMAT_VERSION,
            world_format_version: 2,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            source_world_id: game
                .primary_competition()
                .map(|competition| competition.id.clone())
                .unwrap_or_default(),
            source_world_kind: game
                .primary_competition()
                .map(|competition| competition.kind.stored().to_string())
                .unwrap_or_default(),
            followed_region_ids_json: serde_json::to_string(&game.followed_region_ids)
                .map_err(|_| game_persistence_write_error())?,
            followed_competition_ids_json: serde_json::to_string(&game.followed_competition_ids)
                .map_err(|_| game_persistence_write_error())?,
            extra_translations_json,
            package_lockfile_json,
        },
    )?;

    for manager in &managers {
        manager_repo::upsert_manager(conn, manager)?;
    }
    team_repo::upsert_teams(conn, &game.teams)?;
    journal_repo::persist_cash_journal(conn, game)?;
    // Retirees first: archiving one deletes his row from `players`, and until then that row
    // still holds his club's shirt. A newcomer given the number he left would collide with it
    // on the club's unique shirt index, and the whole save would fail (#1004).
    retired_player_repo::archive_retired_players(conn, &game.retired_players)?;
    // The reorder above is the #1004 fix. This keeps the earlier rule that the archive wins over
    // a roster that still lists one of them (the in-memory archive moves retirees off the roster,
    // so only an overlapping roster reaches this): he is not written back.
    let archived: HashSet<&str> = game
        .retired_players
        .iter()
        .map(|retiree| retiree.id.as_str())
        .collect();
    let active: Vec<&Player> = game
        .players
        .iter()
        .filter(|player| !archived.contains(player.id.as_str()))
        .collect();
    player_repo::upsert_players(conn, &active)?;
    staff_repo::replace_staff_list(conn, &game.staff)?;
    message_repo::replace_messages(conn, &game.messages)?;
    archived_message_repo::archive_messages(conn, &game.archived_messages)?;
    news_repo::sync_news_list(conn, &game.news)?;

    if let Some(ref league) = game.league {
        league_repo::upsert_league(conn, league)?;
    }
    competition_repo::replace_competitions(conn, &game.competitions)?;
    edition_archive_repo::persist_new_editions(conn, &game.edition_archive)?;
    custom_tactic_repo::replace_custom_tactics(conn, &game.custom_tactics)?;
    retired_manager_repo::archive_retired_managers(conn, &game.retired_managers)?;
    national_team_repo::replace_national_teams(conn, &game.national_teams)?;

    let objective_rows: Vec<objective_repo::BoardObjectiveRow> = game
        .board_objectives
        .iter()
        .map(|objective| objective_repo::BoardObjectiveRow {
            id: objective.id.clone(),
            description: objective.description.clone(),
            target: objective.target,
            objective_type: objective.objective_type.stored().to_string(),
            met: objective.met,
        })
        .collect();
    objective_repo::upsert_objectives(conn, &objective_rows)?;

    let scouting_rows: Vec<scouting_repo::ScoutingAssignmentRow> = game
        .scouting_assignments
        .iter()
        .map(|assignment| scouting_repo::ScoutingAssignmentRow {
            id: assignment.id.clone(),
            scout_id: assignment.scout_id.clone(),
            player_id: assignment.player_id.clone(),
            days_remaining: assignment.days_remaining,
        })
        .collect();
    scouting_repo::upsert_scouting_list(conn, &scouting_rows)?;

    let scouted_rows = game
        .scouted_players
        .iter()
        .map(|scouted| {
            Ok(scouting_repo::ScoutedPlayerRow {
                player_id: scouted.player_id.clone(),
                scouted_on: scouted.scouted_on.clone(),
                attributes_json: serde_json::to_string(&scouted.attributes)
                    .map_err(|_| game_persistence_write_error())?,
                potential_low: scouted.potential.map(|range| range.low),
                potential_high: scouted.potential.map(|range| range.high),
                scout_name: scouted.scout_name.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    scouting_repo::upsert_scouted_players_list(conn, &scouted_rows)?;

    let youth_scouting_rows: Vec<scouting_repo::YouthScoutingAssignmentRow> = game
        .youth_scouting_assignments
        .iter()
        .map(|assignment| scouting_repo::YouthScoutingAssignmentRow {
            id: assignment.id.clone(),
            scout_id: assignment.scout_id.clone(),
            region: assignment.region.stored().to_string(),
            objective: assignment.objective.stored().to_string(),
            target_position: assignment
                .target_position
                .as_ref()
                .map(|position| position.stored().to_string()),
            days_remaining: assignment.days_remaining,
        })
        .collect();
    scouting_repo::upsert_youth_scouting_list(conn, &youth_scouting_rows)?;

    Ok(())
}

pub struct GamePersistenceReader;

fn backend_error_with_param(key: &str, param_name: &str, param_value: &str) -> String {
    let mut message = String::with_capacity(key.len() + param_name.len() + param_value.len() + 2);
    message.push_str(key);
    message.push('?');
    message.push_str(param_name);
    message.push('=');
    message.push_str(param_value);
    message
}

fn game_meta_missing_error() -> String {
    "be.error.gamePersistence.gameMetaMissing".to_string()
}

fn invalid_start_date_error() -> String {
    "be.error.gamePersistence.invalidStartDate".to_string()
}

fn invalid_game_date_error() -> String {
    "be.error.gamePersistence.invalidGameDate".to_string()
}

fn manager_not_found_error(manager_id: &str) -> String {
    backend_error_with_param(
        "be.error.gamePersistence.managerNotFound",
        "managerId",
        manager_id,
    )
}

fn game_persistence_load_error() -> String {
    "be.error.gamePersistence.loadFailed".to_string()
}

/// Whether `error_key`, from [`GamePersistenceReader::read_game`], says the career is not in the
/// file: no meta row, no manager, a date that is not one. Every other failure there reads as
/// `loadFailed`, which stands as much for a SQLite read that failed as for a stored value that
/// did not parse, so it is no verdict on the file (#1640).
pub(crate) fn names_absent_data(error_key: &str) -> bool {
    let without_values = |key: &str| key.split('?').next().unwrap_or_default().to_string();
    let key = without_values(error_key);
    [
        game_meta_missing_error(),
        invalid_start_date_error(),
        invalid_game_date_error(),
        manager_not_found_error(""),
    ]
    .iter()
    .any(|absent| without_values(absent) == key)
}

impl GamePersistenceReader {
    pub fn read_game(db: &GameDatabase) -> Result<Game, String> {
        let conn = db.conn();
        // The meta row's JSON columns: one that does not parse reads as its default and is kept in
        // unreadable_records, never silently lost (`json_column`).
        let meta_cell = |column: &'static str| Cell::new("game_meta", "singleton", column);

        let meta = meta_repo::load_meta(conn)?.ok_or_else(game_meta_missing_error)?;

        let start_date =
            Moment::parse_rfc3339(&meta.start_date).ok_or_else(invalid_start_date_error)?;
        let game_date =
            Moment::parse_rfc3339(&meta.game_date).ok_or_else(invalid_game_date_error)?;

        let mut clock = GameClock::new(start_date);
        clock.current_date = game_date;

        let manager = manager_repo::load_manager(conn, &meta.manager_id)?
            .ok_or_else(|| manager_not_found_error(&meta.manager_id))?;
        let mut managers = manager_repo::load_all_managers(conn)?;
        if managers.is_empty() {
            managers.push(manager.clone());
        }
        let teams = team_repo::load_all_teams(conn)?;
        let players = player_repo::load_all_players(conn)?;
        let staff = staff_repo::load_all_staff(conn)?;
        let messages = message_repo::load_all_messages(conn)?;
        let archived_messages = archived_message_repo::load_archived_messages(conn)?;
        let news = news_repo::load_all_news(conn)?;
        let league = league_repo::load_league(conn)?;
        let mut competitions = competition_repo::load_competitions(conn)?;
        let edition_archive = edition_archive_repo::load_editions(conn)?.into();
        let custom_tactics = custom_tactic_repo::load_custom_tactics(conn)?;
        let retired_players = retired_player_repo::load_retired_players(conn)?;
        let retired_managers = retired_manager_repo::load_retired_managers(conn)?;
        let national_teams = national_team_repo::load_national_teams(conn)?;
        if competitions.is_empty()
            && let Some(existing_league) = league.clone()
        {
            competitions.push(existing_league);
        }

        let objective_rows = objective_repo::load_all_objectives(conn)?;
        let board_objectives: Vec<BoardObjective> = objective_rows
            .into_iter()
            .map(|objective| {
                Ok(BoardObjective {
                    id: objective.id,
                    description: objective.description,
                    target: objective.target,
                    objective_type: parse_objective_type(&objective.objective_type)?,
                    met: objective.met,
                })
            })
            .collect::<Result<_, String>>()?;

        let scouting_rows = scouting_repo::load_all_scouting(conn)?;
        let scouting_assignments: Vec<ScoutingAssignment> = scouting_rows
            .into_iter()
            .map(|assignment| ScoutingAssignment {
                id: assignment.id,
                scout_id: assignment.scout_id,
                player_id: assignment.player_id,
                days_remaining: assignment.days_remaining,
            })
            .collect();
        let scouted_players = scouting_repo::load_all_scouted_players(conn)?
            .into_iter()
            .map(|row| {
                Ok(ScoutedPlayer {
                    player_id: row.player_id,
                    scouted_on: row.scouted_on,
                    attributes: serde_json::from_str(&row.attributes_json)
                        .map_err(|_| game_persistence_load_error())?,
                    // Both ends or neither: a half-written range is no opinion.
                    potential: row
                        .potential_low
                        .zip(row.potential_high)
                        .map(|(low, high)| PotentialRange { low, high }),
                    scout_name: row.scout_name,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let youth_scouting_rows = scouting_repo::load_all_youth_scouting(conn)?;
        let youth_scouting_assignments: Vec<YouthScoutingAssignment> = youth_scouting_rows
            .into_iter()
            .map(|assignment| {
                Ok(YouthScoutingAssignment {
                    id: assignment.id,
                    scout_id: assignment.scout_id,
                    region: parse_youth_region(&assignment.region)?,
                    objective: parse_youth_objective(&assignment.objective)?,
                    target_position: assignment
                        .target_position
                        .as_deref()
                        .map(player_repo::parse_position),
                    days_remaining: assignment.days_remaining,
                })
            })
            .collect::<Result<_, String>>()?;

        // Unlike the columns above, an unreadable board fails the load. Later rules sack managers
        // from this state; reading it as the default would drop every stint, and the next load
        // would adopt the club's current manager as a fresh arrival with a clean slate.
        let board: BoardState =
            serde_json::from_str(&meta.board_json).map_err(|_| game_persistence_load_error())?;
        let mut game = Game {
            seed: meta.seed as u64,
            legacy_world_cup_draw: meta.legacy_world_cup_draw,
            legacy_tactics_imported: meta.legacy_tactics_imported,
            gate_settled_from: meta.gate_settled_from.clone(),
            last_season_rollover_on: meta.last_season_rollover_on.clone(),
            last_season_rollover_journal_len: meta.last_season_rollover_journal_len,
            career_token: 0,
            revision: 0,
            clock,
            manager_id: meta.manager_id.clone(),
            managers,
            manager,
            teams,
            players,
            staff,
            messages,
            news,
            competitions,
            national_teams,
            followed_region_ids: json_column::read(
                conn,
                meta_cell("active_region_ids_json"),
                &meta.followed_region_ids_json,
            ),
            followed_competition_ids: json_column::read(
                conn,
                meta_cell("active_competition_ids_json"),
                &meta.followed_competition_ids_json,
            ),
            league,
            scouting_assignments,
            youth_scouting_assignments,
            scouted_players,
            board_objectives,
            season_context: domain::season::SeasonContext::default(),
            days_since_last_job_offer: meta.days_since_last_job_offer,
            available_staff_market_last_activity_date: meta
                .available_staff_market_last_activity_date,
            vacant_team_days: json_column::read(
                conn,
                meta_cell("vacant_team_days_json"),
                &meta.vacant_team_days_json,
            ),
            edition_archive,
            custom_tactics,
            retired_players,
            calendar_fingerprint: None,
            day_start: None,
            retired_managers,
            archived_messages,
            world_history: json_column::read_or_else(
                conn,
                meta_cell("world_history_json"),
                &meta.world_history_json,
                WorldHistoryArchive::default,
            ),
            // A malformed ledger reads as empty rather than failing the load:
            // refusing to open an entire career over one bookkeeping column would
            // be the worse trade. The cell is logged and kept in unreadable_records,
            // and `SaveManager::load_game` rebuilds the ledger from the inbox; this
            // reader only reports what is stored.
            emitted_events: json_column::read(
                conn,
                meta_cell("emitted_events_json"),
                &meta.emitted_events_json,
            ),
            extra_translations: json_column::read(
                conn,
                meta_cell("extra_translations_json"),
                &meta.extra_translations_json,
            ),
            package_lockfile: if meta.package_lockfile_json.trim().is_empty() {
                Vec::new()
            } else {
                serde_json::from_str(&meta.package_lockfile_json)
                    .map_err(|_| "be.error.gamePersistence.loadFailed".to_string())?
            },
            cash_journal: domain::finance::CashJournal::from_vec(journal_repo::load_cash_journal(
                conn,
            )?),
            cash_journal_dirty_ids: Vec::new(),
            squad_floor_top_ups: Vec::new(),
            board,
            // Lost, it reads as a save from before it, and is worked out again on load.
            world_year: json_column::read(
                conn,
                meta_cell("world_year_json"),
                &meta.world_year_json,
            ),
        };
        game.promote_legacy_league();
        for competition in &mut game.competitions {
            // Without its clubs a finished season is refused by the archive, and lost at its end.
            ofm_core::schedule::recover_participants(competition);
            ofm_core::calendar_identity::ensure_competition_calendar(competition);
        }
        game.sync_legacy_league();
        // Seeding the sent-ledger for a pre-v5 save is deliberately NOT done
        // here: this reads whatever is on disk, and "is the ledger empty?" is not
        // the same question as "was this save written before the ledger existed?".
        // `SaveManager::load_game` owns that, gated on the save-format version.
        ofm_core::season_context::refresh_game_context(&mut game);

        Ok(game)
    }
}

impl GamePersistenceReader {
    pub fn read_stats_state(db: &GameDatabase) -> Result<StatsState, String> {
        stats_repo::load_stats_state(db.conn())
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use domain::date::Day;
    use domain::world_history::{
        HistoricalManagerAwardWinner, HistoricalPlayerAwardWinner, HistoricalSeasonAwardsRecord,
        WorldHistoryArchive,
    };
    use domain::{manager::Manager, team::Team};

    /// Pins the stored name of every board objective type.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn objective_types_are_stored_by_name() {
        use ObjectiveType as O;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                O::LeaguePosition; [
                    ("LeaguePosition", O::LeaguePosition),
                    ("LeaguePoints", O::LeaguePoints),
                    ("Wins", O::Wins),
                    ("GoalsScored", O::GoalsScored),
                    ("FinancialStability", O::FinancialStability),
                ]
            ),
            |value| value.stored().to_string(),
            |stored: &str| {
                parse_objective_type(stored)
                    .unwrap_or_else(|error| panic!("{stored:?} does not load back: {error}"))
            },
        );
    }

    /// Pins the stored name of every youth scouting region.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn youth_scouting_regions_are_stored_by_name() {
        use YouthScoutingRegion as R;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                R::Domestic; [
                    ("Domestic", R::Domestic),
                    ("International", R::International),
                ]
            ),
            |value| value.stored().to_string(),
            |stored: &str| {
                parse_youth_region(stored)
                    .unwrap_or_else(|error| panic!("{stored:?} does not load back: {error}"))
            },
        );
    }

    /// Pins the stored name of every youth scouting objective.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn youth_scouting_objectives_are_stored_by_name() {
        use YouthScoutingObjective as O;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                O::Balanced; [
                    ("Balanced", O::Balanced),
                    ("HighPotential", O::HighPotential),
                    ("ReadySoon", O::ReadySoon),
                ]
            ),
            |value| value.stored().to_string(),
            |stored: &str| {
                parse_youth_objective(stored)
                    .unwrap_or_else(|error| panic!("{stored:?} does not load back: {error}"))
            },
        );
    }

    fn sample_meta(start_date: &str, game_date: &str, manager_id: &str) -> meta_repo::GameMeta {
        meta_repo::GameMeta {
            save_id: "save-1".to_string(),
            save_name: "Career".to_string(),
            manager_id: manager_id.to_string(),
            start_date: start_date.to_string(),
            game_date: game_date.to_string(),
            created_at: "2026-07-01T00:00:00+00:00".to_string(),
            last_played_at: "2026-07-01T00:00:00+00:00".to_string(),
            vacant_team_days_json: "{}".to_string(),
            world_history_json: "{}".to_string(),
            available_staff_market_last_activity_date: Some("2026-07-01".to_string()),
            save_format_version: 2,
            world_format_version: 2,
            app_version: String::new(),
            source_world_id: String::new(),
            source_world_kind: String::new(),
            followed_region_ids_json: "[]".to_string(),
            followed_competition_ids_json: "[]".to_string(),
            extra_translations_json: "{}".to_string(),
            package_lockfile_json: "[]".to_string(),
            emitted_events_json: "[]".to_string(),
            seed: 0,
            legacy_world_cup_draw: false,
            legacy_tactics_imported: false,
            gate_settled_from: None,
            last_season_rollover_on: None,
            days_since_last_job_offer: None,
            board_json: "{}".to_string(),
            last_season_rollover_journal_len: None,
            world_year_json: "{}".to_string(),
        }
    }

    fn sample_world_history() -> WorldHistoryArchive {
        let mut archive = WorldHistoryArchive::default();
        archive.upsert_rivalry("team-1", "team-2", 84, Some(2027));
        archive.record_season_awards(HistoricalSeasonAwardsRecord {
            season: 2031,
            competition_id: Some("league-7".to_string()),
            golden_boot: Some(HistoricalPlayerAwardWinner {
                player_id: "player-9".to_string(),
                player_name: "Goals McGee".to_string(),
                team_id: "team-1".to_string(),
                team_name: "Alpha FC".to_string(),
                value: 27.0,
            }),
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: Some(HistoricalManagerAwardWinner {
                manager_id: "mgr-1".to_string(),
                manager_name: "Alex Manager".to_string(),
                team_id: "team-1".to_string(),
                team_name: "Alpha FC".to_string(),
                value: 91.0,
                win_rate: Some(72.2),
            }),
        });
        archive
            .departed_contenders
            .push(domain::world_history::DepartedContender {
                competition_id: "league-8".to_string(),
                player_id: "player-10".to_string(),
                player_name: "Old Timer".to_string(),
                date_of_birth: "1990-02-03".to_string(),
                position: domain::player::Position::Goalkeeper,
                team_id: Some("team-2".to_string()),
                former_team_ids: vec!["team-1".to_string()],
                stats: domain::player::PlayerSeasonStats {
                    appearances: 31,
                    clean_sheets: 14,
                    last_club_id: Some("team-1".to_string()),
                    ..Default::default()
                },
                season: 2031,
                left_on: "2032-05-20".to_string(),
                players_ahead: 7,
            });
        archive
    }

    fn sample_game_with_clock(start_year: i32, current_day: u32) -> Game {
        let manager = Manager::new(
            "mgr-1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let team = Team::new(
            "team-1".to_string(),
            "Alpha FC".to_string(),
            "AFC".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Alpha Park".to_string(),
            20_000,
        );
        let mut game = Game::new(
            GameClock::new(Day::from_ymd(start_year, 7, 1).unwrap().midnight()),
            manager,
            vec![team],
            vec![],
            vec![],
            vec![],
        );
        game.clock.current_date = Day::from_ymd(start_year, 7, current_day)
            .unwrap()
            .midnight();
        game
    }

    /// Given a game with a seed — one past `i64::MAX`, so a column that cannot hold
    ///       a `u64` is not hidden by a small one,
    /// When it is saved and loaded,
    /// Then it has the same seed, and so the same days to come.
    #[test]
    fn a_games_seed_survives_a_save_and_load() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2026, 1);
        game.seed = 0xDEAD_BEEF_DEAD_BEEF;
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();

        assert_eq!(loaded.seed, 0xDEAD_BEEF_DEAD_BEEF);
    }

    /// Given a saved game whose board_json cell holds text that is not a board state
    /// When it is read
    /// Then the read fails with the load-failed key, rather than reading the default board and
    ///      letting the next save overwrite the stints
    #[test]
    fn an_unreadable_board_state_fails_the_read() {
        let db = GameDatabase::open_in_memory().unwrap();
        let game = sample_game_with_clock(2026, 1);
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();
        db.conn()
            .execute("UPDATE game_meta SET board_json = '{\"stints\": [oops'", [])
            .unwrap();

        let error = GamePersistenceReader::read_game(&db).err();

        assert_eq!(
            error.as_deref(),
            Some("be.error.gamePersistence.loadFailed")
        );
    }

    /// Given a game that draws its World Cups the old way, and one that does not,
    /// When each is saved and loaded,
    /// Then each loads as it was saved.
    #[test]
    fn a_games_world_cup_draw_mode_survives_a_save_and_load() {
        for legacy in [true, false] {
            let db = GameDatabase::open_in_memory().unwrap();
            let mut game = sample_game_with_clock(2026, 1);
            game.legacy_world_cup_draw = legacy;
            GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

            let loaded = GamePersistenceReader::read_game(&db).unwrap();

            assert_eq!(loaded.legacy_world_cup_draw, legacy);
        }
    }

    /// Given a career whose old browser tactics have been copied in, and one whose have not
    /// When each is saved
    /// Then the .db itself holds the mark (read back with plain SQL, not through the loader), and
    ///      each loads as it was saved.
    #[test]
    fn the_legacy_tactics_import_mark_is_written_to_the_save() {
        for imported in [true, false] {
            let db = GameDatabase::open_in_memory().unwrap();
            let mut game = sample_game_with_clock(2026, 1);
            game.legacy_tactics_imported = imported;
            GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

            let stored: bool = db
                .conn()
                .query_row("SELECT legacy_tactics_imported FROM game_meta", [], |row| {
                    row.get(0)
                })
                .unwrap();
            let loaded = GamePersistenceReader::read_game(&db).unwrap();

            assert_eq!(stored, imported);
            assert_eq!(loaded.legacy_tactics_imported, imported);
        }
    }

    /// Given a career that follows one region and two competitions
    /// When it is saved
    /// Then the save file itself holds them, in the columns every build reads
    #[test]
    fn what_the_career_follows_is_written_to_the_save() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2026, 1);
        game.followed_region_ids = vec!["europe".to_string()];
        game.followed_competition_ids = vec!["eng-1".to_string(), "eng-cup".to_string()];

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert_eq!(meta.followed_region_ids_json, r#"["europe"]"#);
        assert_eq!(meta.followed_competition_ids_json, r#"["eng-1","eng-cup"]"#);
        let columns: (String, String) = db
            .conn()
            .query_row(
                "SELECT active_region_ids_json, active_competition_ids_json FROM game_meta",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            columns,
            (
                meta.followed_region_ids_json,
                meta.followed_competition_ids_json
            )
        );
    }

    /// Given a save file whose columns name one region and one competition, as an earlier build
    ///       wrote them
    /// When it is read
    /// Then the career follows exactly those
    #[test]
    fn a_save_from_an_earlier_build_keeps_what_the_career_follows() {
        let db = GameDatabase::open_in_memory().unwrap();
        let game = sample_game_with_clock(2026, 1);
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();
        db.conn()
            .execute(
                r#"UPDATE game_meta SET active_region_ids_json = '["asia"]',
                   active_competition_ids_json = '["jpn-1"]'"#,
                [],
            )
            .unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();

        assert_eq!(loaded.followed_region_ids, ["asia"]);
        assert_eq!(loaded.followed_competition_ids, ["jpn-1"]);
    }

    /// Given a career whose last season ended on 25 May 2027, and one that has not reached a season
    ///      end yet
    /// When each is saved
    /// Then the .db itself holds the date, or NULL (read back with plain SQL, not through the
    ///      loader), and each loads as it was saved.
    #[test]
    fn the_last_season_rollover_is_written_to_the_save() {
        for rollover in [Some("2027-05-25"), None] {
            let db = GameDatabase::open_in_memory().unwrap();
            let mut game = sample_game_with_clock(2027, 6);
            game.last_season_rollover_on = rollover.map(str::to_string);
            GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

            let stored: Option<String> = db
                .conn()
                .query_row("SELECT last_season_rollover_on FROM game_meta", [], |row| {
                    row.get(0)
                })
                .unwrap();
            let loaded = GamePersistenceReader::read_game(&db).unwrap();

            assert_eq!(stored.as_deref(), rollover);
            assert_eq!(loaded.last_season_rollover_on.as_deref(), rollover);
        }
    }

    /// Given a career whose season ended with 7 journal posts, including a same-day fee before the cutoff
    /// When a later same-day fee is posted, then the game is saved and loaded
    /// Then the restored cursor still counts only the post-cutoff fee
    #[test]
    fn the_rollover_journal_len_is_written_to_the_save() {
        use domain::finance::{CashJournal, CashKind, CashPost};
        use ofm_core::transfers::{available_transfer_budget, settled_transfer_spend};

        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2027, 6);
        game.teams[0].transfer_budget = 100_000;
        let mut posts: Vec<CashPost> = (0..6)
            .map(|i| CashPost {
                id: format!("pre-{i}"),
                club_id: "team-1".into(),
                amount: 1,
                kind: CashKind::Matchday,
                date: "2027-05-01".into(),
            })
            .collect();
        posts.push(CashPost {
            id: "pre-cutoff-fee".into(),
            club_id: "team-1".into(),
            amount: -50_000,
            kind: CashKind::TransferFeeOut,
            date: "2027-05-25".into(),
        });
        game.cash_journal = CashJournal::from_vec(posts);
        game.last_season_rollover_on = Some("2027-05-25".to_string());
        game.last_season_rollover_journal_len = Some(7);
        game.cash_journal.extend([CashPost {
            id: "post-cutoff-fee".into(),
            club_id: "team-1".into(),
            amount: -80_000,
            kind: CashKind::TransferFeeOut,
            date: "2027-05-25".into(),
        }]);
        game.teams[0].finance = game.cash_journal.cash_for("team-1");

        assert_eq!(settled_transfer_spend(&game, "team-1"), 80_000);
        assert_eq!(available_transfer_budget(&game, &game.teams[0]), 20_000);

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let stored: Option<u32> = db
            .conn()
            .query_row(
                "SELECT last_season_rollover_journal_len FROM game_meta",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let loaded = GamePersistenceReader::read_game(&db).unwrap();

        assert_eq!(stored, Some(7));
        assert_eq!(loaded.last_season_rollover_journal_len, Some(7));
        assert_eq!(settled_transfer_spend(&loaded, "team-1"), 80_000);
        assert_eq!(available_transfer_budget(&loaded, &loaded.teams[0]), 20_000);
    }

    /// Given a career whose gates are settled from a date, with a gate paid for one fixture
    /// When it is saved and loaded
    /// Then the date and the fixture-keyed gate come back, and the journal still matches cash.
    #[test]
    fn per_fixture_gates_survive_a_save_and_load() {
        use domain::finance::CashKind;
        use ofm_core::finances::journal::{PostRequest, journal_matches_cash, post_all};

        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2026, 6);
        game.gate_settled_from = Some("2026-07-01".to_string());
        let paid_on = game.clock.today();
        post_all(
            &mut game,
            &[PostRequest::new("team-1", 480_000, CashKind::Matchday, paid_on).with_id("gate-f1")],
        )
        .unwrap();
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();

        assert_eq!(loaded.gate_settled_from.as_deref(), Some("2026-07-01"));
        assert!(loaded.cash_journal.iter().any(|post| post.id == "gate-f1"
            && post.amount == 480_000
            && post.kind == CashKind::Matchday));
        assert_eq!(loaded.teams[0].finance, game.teams[0].finance);
        assert!(journal_matches_cash(&loaded));
    }

    #[test]
    fn read_game_does_not_invent_opening_balances() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2026, 1);
        game.teams[0].finance = 1_000_000;
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();
        assert!(loaded.cash_journal.is_empty());
        assert!(loaded.cash_journal_dirty_ids.is_empty());
        assert_eq!(loaded.teams[0].finance, 1_000_000);
    }

    #[test]
    fn read_game_returns_backend_key_when_game_meta_is_missing() {
        let db = GameDatabase::open_in_memory().unwrap();

        let result = GamePersistenceReader::read_game(&db);

        assert_eq!(
            result.unwrap_err(),
            "be.error.gamePersistence.gameMetaMissing"
        );
    }

    #[test]
    fn read_game_returns_backend_key_when_start_date_is_invalid() {
        let db = GameDatabase::open_in_memory().unwrap();
        meta_repo::upsert_meta(
            db.conn(),
            &sample_meta("not-a-date", "2026-07-01T00:00:00+00:00", "mgr-1"),
        )
        .unwrap();

        let result = GamePersistenceReader::read_game(&db);

        assert_eq!(
            result.unwrap_err(),
            "be.error.gamePersistence.invalidStartDate"
        );
    }

    #[test]
    fn read_game_returns_backend_key_when_game_date_is_invalid() {
        let db = GameDatabase::open_in_memory().unwrap();
        meta_repo::upsert_meta(
            db.conn(),
            &sample_meta("2026-07-01T00:00:00+00:00", "not-a-date", "mgr-1"),
        )
        .unwrap();

        let result = GamePersistenceReader::read_game(&db);

        assert_eq!(
            result.unwrap_err(),
            "be.error.gamePersistence.invalidGameDate"
        );
    }

    #[test]
    fn read_game_returns_backend_key_when_manager_is_missing() {
        let db = GameDatabase::open_in_memory().unwrap();
        meta_repo::upsert_meta(
            db.conn(),
            &sample_meta(
                "2026-07-01T00:00:00+00:00",
                "2026-07-01T00:00:00+00:00",
                "mgr-missing",
            ),
        )
        .unwrap();

        let result = GamePersistenceReader::read_game(&db);

        assert_eq!(
            result.unwrap_err(),
            "be.error.gamePersistence.managerNotFound?managerId=mgr-missing"
        );
    }

    #[test]
    fn write_game_persists_arbitrary_year_clock_metadata() {
        let db = GameDatabase::open_in_memory().unwrap();
        let game = sample_game_with_clock(2032, 18);

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert_eq!(meta.start_date, "2032-07-01T00:00:00+00:00");
        assert_eq!(meta.game_date, "2032-07-18T00:00:00+00:00");
    }

    #[test]
    fn write_and_read_game_preserves_world_history_archive() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2032, 18);
        game.world_history = sample_world_history();

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(loaded.world_history, game.world_history);
    }

    #[test]
    fn retiring_last_seasons_news_removes_it_from_the_file() {
        // Asserted against the database, not a reload: the rollover clears
        // `game.news`, and with upsert-only writes the rows stayed in the file
        // and the whole previous season came back on the next load. A test that
        // only compared the loaded `Game` to the written one would agree with
        // itself and never notice.
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2032, 18);
        game.news.push(domain::news::NewsArticle::new(
            "roundup_md1".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2032-05-18".to_string(),
            domain::news::NewsCategory::LeagueRoundup,
        ));
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        game.news.clear();
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let remaining: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM news", [], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn write_and_read_game_preserves_the_sent_ledger() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2032, 18);
        // The message is gone from the inbox, the ledger entry is not — which is
        // the whole reason the ledger exists. A round trip must keep it that way,
        // or the generator re-announces on the next advance.
        game.emitted_events
            .insert("world_cup_champion_2030".to_string());
        game.emitted_events.insert("promotion_2032".to_string());

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(loaded.emitted_events, game.emitted_events);
        assert!(loaded.messages.is_empty());
    }

    #[test]
    fn reading_a_game_does_not_seed_the_sent_ledger() {
        // Seeding is a save-format migration and belongs to `load_game`, which
        // knows the version on disk. This reader only reports what is stored —
        // an empty ledger here means the save has one and nothing has been
        // announced yet, not that the save predates the ledger.
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2032, 18);
        game.messages.push(domain::message::InboxMessage::new(
            "world_cup_champion_2030".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2030-07-15".to_string(),
        ));
        game.emitted_events.clear();

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();
        assert!(loaded.emitted_events.is_empty());
    }

    #[test]
    fn write_and_read_game_preserves_available_staff_market_activity_date() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2032, 18);
        game.available_staff_market_last_activity_date = Some("2032-07-18".to_string());

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(
            loaded.available_staff_market_last_activity_date.as_deref(),
            Some("2032-07-18")
        );
    }

    fn sample_message(id: &str) -> domain::message::InboxMessage {
        domain::message::InboxMessage::new(
            id.to_string(),
            "Subject".to_string(),
            "Body".to_string(),
            "Board".to_string(),
            "2032-07-18".to_string(),
        )
    }

    /// Saving re-writes an existing database rather than a fresh one, so a message the player
    /// deleted has to be *removed* from the table, not merely left un-upserted. Writing into a
    /// fresh database would pass even while the bug was live — the second write must land on the
    /// same connection for this to bite.
    #[test]
    fn deleted_messages_stay_deleted_when_the_same_database_is_written_again() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut game = sample_game_with_clock(2032, 18);
        game.messages = vec![sample_message("msg-1"), sample_message("msg-2")];

        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        game.messages.retain(|message| message.id == "msg-1");
        GamePersistenceWriter::write_game(&db, &game, "save-1", "Career").unwrap();

        let loaded = GamePersistenceReader::read_game(&db).unwrap();
        let ids: Vec<&str> = loaded
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        assert_eq!(ids, vec!["msg-1"]);
    }

    #[test]
    fn parse_objective_type_returns_backend_key_when_value_is_unknown() {
        let result = parse_objective_type("UnknownObjective");

        assert_eq!(result.unwrap_err(), "be.error.gamePersistence.loadFailed");
    }

    #[test]
    fn parse_youth_region_returns_backend_key_when_value_is_unknown() {
        let result = parse_youth_region("MoonBase");

        assert_eq!(result.unwrap_err(), "be.error.gamePersistence.loadFailed");
    }

    #[test]
    fn parse_youth_objective_returns_backend_key_when_value_is_unknown() {
        let result = parse_youth_objective("SuperProspect");

        assert_eq!(result.unwrap_err(), "be.error.gamePersistence.loadFailed");
    }
}

stored_enum!(ObjectiveType {
    LeaguePosition => "LeaguePosition",
    LeaguePoints => "LeaguePoints",
    Wins => "Wins",
    GoalsScored => "GoalsScored",
    FinancialStability => "FinancialStability",
});

stored_enum!(YouthScoutingRegion {
    Domestic => "Domestic",
    International => "International",
});

stored_enum!(YouthScoutingObjective {
    Balanced => "Balanced",
    HighPotential => "HighPotential",
    ReadySoon => "ReadySoon",
});

// These three have no sensible default, so a name no variant has is a load error.
fn parse_objective_type(value: &str) -> Result<ObjectiveType, String> {
    ObjectiveType::from_stored(value).ok_or_else(game_persistence_load_error)
}

fn parse_youth_region(value: &str) -> Result<YouthScoutingRegion, String> {
    YouthScoutingRegion::from_stored(value).ok_or_else(game_persistence_load_error)
}

fn parse_youth_objective(value: &str) -> Result<YouthScoutingObjective, String> {
    YouthScoutingObjective::from_stored(value).ok_or_else(game_persistence_load_error)
}
