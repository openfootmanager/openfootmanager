use crate::json_column::{self, Cell};
use crate::stored_enum::{StoredEnum, stored_enum};
use domain::team::{
    Facilities, FinancialTransaction, PlayStyle, PlayerRole, Sponsorship, TacticsPhaseSettings,
    Team, TeamColors, TeamMedia, TrainingFocus, TrainingIntensity, TrainingSchedule,
};
use rusqlite::{Connection, params};

const GAME_PERSISTENCE_LOAD_ERROR: &str = "be.error.gamePersistence.loadFailed";
const GAME_PERSISTENCE_WRITE_ERROR: &str = "be.error.gamePersistence.writeFailed";

/// Insert or replace a team row.
pub fn upsert_team(conn: &Connection, t: &Team) -> Result<(), String> {
    let starting_xi_json = serde_json::to_string(&t.starting_xi_ids)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let form_json =
        serde_json::to_string(&t.form).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let history_json =
        serde_json::to_string(&t.history).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let training_groups_json = serde_json::to_string(&t.training_groups)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let match_roles_json = serde_json::to_string(&t.match_roles)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let financial_ledger_json = serde_json::to_string(&t.financial_ledger)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let sponsorship_json = serde_json::to_string(&t.sponsorship)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let facilities_json = serde_json::to_string(&t.facilities)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let media_json =
        serde_json::to_string(&t.media).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let player_roles_json = serde_json::to_string(&t.player_roles)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let tactics_phase_json = serde_json::to_string(&t.tactics_phase)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let slot_positions_json = serde_json::to_string(&t.slot_positions)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let slot_spots_json = serde_json::to_string(&t.slot_spots)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let play_style_str = t.play_style.stored().to_string();
    let kit_pattern_str = t.kit_pattern.to_string();
    let training_focus_str = t.training_focus.stored().to_string();
    let training_intensity_str = t.training_intensity.stored().to_string();
    let training_schedule_str = t.training_schedule.stored().to_string();

    conn.execute(
        "INSERT OR REPLACE INTO teams
         (id, name, short_name, country, football_nation, city, stadium_name, stadium_capacity,
          finance, manager_id, reputation, wage_budget, transfer_budget,
         season_income, season_expenses, formation, play_style,
         training_focus, training_intensity, training_schedule,
         founded_year, colors_primary, colors_secondary,
         starting_xi_ids, match_roles, form, history, training_groups, financial_ledger, sponsorship, facilities, media_json, kit_pattern,
         player_roles_json, tactics_phase_json, slot_positions_json, slot_spots_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37)",
        params![
            t.id,
            t.name,
            t.short_name,
            t.country,
            t.football_nation,
            t.city,
            t.stadium_name,
            t.stadium_capacity,
            t.finance,
            t.manager_id,
            t.reputation,
            t.wage_budget,
            t.transfer_budget,
            t.season_income,
            t.season_expenses,
            t.formation,
            play_style_str,
            training_focus_str,
            training_intensity_str,
            training_schedule_str,
            t.founded_year,
            t.colors.primary,
            t.colors.secondary,
            starting_xi_json,
            match_roles_json,
            form_json,
            history_json,
            training_groups_json,
            financial_ledger_json,
            sponsorship_json,
            facilities_json,
            media_json,
            kit_pattern_str,
            player_roles_json,
            tactics_phase_json,
            slot_positions_json,
            slot_spots_json,
        ],
    )
    .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    Ok(())
}

/// Insert or replace multiple teams in a single transaction.
pub fn upsert_teams(conn: &Connection, teams: &[Team]) -> Result<(), String> {
    for t in teams {
        upsert_team(conn, t)?;
    }
    Ok(())
}

stored_enum!(PlayStyle {
    Balanced => "Balanced",
    Attacking => "Attacking",
    Defensive => "Defensive",
    Possession => "Possession",
    Counter => "Counter",
    HighPress => "HighPress",
});

// Also the stored text of a player's own training focus (`player_repo`).
stored_enum!(TrainingFocus {
    Physical => "Physical",
    Technical => "Technical",
    Tactical => "Tactical",
    Defending => "Defending",
    Attacking => "Attacking",
    Recovery => "Recovery",
});

stored_enum!(TrainingIntensity {
    Low => "Low",
    Medium => "Medium",
    High => "High",
});

stored_enum!(TrainingSchedule {
    Intense => "Intense",
    Balanced => "Balanced",
    Light => "Light",
});

/// A name no variant has loads as a balanced style.
fn parse_play_style(s: &str) -> PlayStyle {
    PlayStyle::from_stored(s).unwrap_or(PlayStyle::Balanced)
}

/// A name no variant has loads as physical training.
fn parse_training_focus(s: &str) -> TrainingFocus {
    TrainingFocus::from_stored(s).unwrap_or(TrainingFocus::Physical)
}

/// A name no variant has loads as medium intensity.
fn parse_training_intensity(s: &str) -> TrainingIntensity {
    TrainingIntensity::from_stored(s).unwrap_or(TrainingIntensity::Medium)
}

/// A name no variant has loads as a balanced schedule.
fn parse_training_schedule(s: &str) -> TrainingSchedule {
    TrainingSchedule::from_stored(s).unwrap_or(TrainingSchedule::Balanced)
}

fn row_to_team(conn: &Connection, row: &rusqlite::Row) -> rusqlite::Result<Team> {
    let id: String = row.get(0)?;
    // A JSON column that does not parse reads as its default and is kept in unreadable_records,
    // never silently lost (`json_column`).
    let cell = |column: &'static str| Cell::new("teams", &id, column);
    let starting_xi_json: String = row.get(23)?;
    let match_roles_json: String = row.get(24)?;
    let form_json: String = row.get(25)?;
    let history_json: String = row.get(26)?;
    let training_groups_json: String = row.get(27)?;
    let financial_ledger_json: String = row.get(28)?;
    let sponsorship_json: String = row.get(29)?;
    let facilities_json: String = row.get(30)?;
    let play_style_str: String = row.get(16)?;
    let training_focus_str: String = row.get(17)?;
    let training_intensity_str: String = row.get(18)?;
    let training_schedule_str: String = row.get(19)?;
    let media_json: String = row.get(31).unwrap_or_else(|_| "{}".to_string());
    let kit_pattern_str: String = row.get::<_, String>(32)?;
    let player_roles_json: String = row.get(33).unwrap_or_else(|_| "{}".to_string());
    let tactics_phase_json: String = row.get(34).unwrap_or_else(|_| "{}".to_string());
    let slot_positions_json: String = row.get(35).unwrap_or_else(|_| "[]".to_string());
    let slot_spots_json: String = row.get(36).unwrap_or_else(|_| "[]".to_string());

    Ok(Team {
        id: id.clone(),
        name: row.get(1)?,
        short_name: row.get(2)?,
        country: row.get(3)?,
        football_nation: row.get(4)?,
        city: row.get(5)?,
        stadium_name: row.get(6)?,
        stadium_capacity: row.get(7)?,
        finance: row.get(8)?,
        manager_id: row.get(9)?,
        reputation: row.get(10)?,
        wage_budget: row.get(11)?,
        transfer_budget: row.get(12)?,
        season_income: row.get(13)?,
        season_expenses: row.get(14)?,
        financial_ledger: json_column::read::<Vec<FinancialTransaction>>(
            conn,
            cell("financial_ledger"),
            &financial_ledger_json,
        ),
        sponsorship: json_column::read::<Option<Sponsorship>>(
            conn,
            cell("sponsorship"),
            &sponsorship_json,
        ),
        facilities: json_column::read::<Facilities>(conn, cell("facilities"), &facilities_json),
        formation: row.get(15)?,
        play_style: parse_play_style(&play_style_str),
        training_focus: parse_training_focus(&training_focus_str),
        training_intensity: parse_training_intensity(&training_intensity_str),
        training_schedule: parse_training_schedule(&training_schedule_str),
        training_groups: json_column::read(conn, cell("training_groups"), &training_groups_json),
        founded_year: row.get(20)?,
        colors: TeamColors {
            primary: row.get(21)?,
            secondary: row.get(22)?,
        },
        kit_pattern: kit_pattern_str.parse().map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                32,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid teams.kit_pattern",
                )),
            )
        })?,
        media: json_column::read_or_else(conn, cell("media_json"), &media_json, TeamMedia::default),
        starting_xi_ids: json_column::read(conn, cell("starting_xi_ids"), &starting_xi_json),
        match_roles: json_column::read(conn, cell("match_roles"), &match_roles_json),
        player_roles: read_player_roles(conn, cell("player_roles_json"), &player_roles_json),
        tactics_phase: read_tactics_phase(conn, cell("tactics_phase_json"), &tactics_phase_json),
        slot_positions: json_column::read(conn, cell("slot_positions_json"), &slot_positions_json),
        slot_spots: json_column::read(conn, cell("slot_spots_json"), &slot_spots_json),
        form: json_column::read(conn, cell("form"), &form_json),
        history: json_column::read(conn, cell("history"), &history_json),
    })
}

/// A team's role for each player, as stored: a map of player id to role. A role that does not
/// read is left out, as before, but then the whole cell is kept in unreadable_records, so the
/// dropped role can be recovered (`json_column::quarantine`).
fn read_player_roles(
    conn: &Connection,
    cell: Cell<'_>,
    text: &str,
) -> std::collections::HashMap<String, PlayerRole> {
    let raw: std::collections::HashMap<String, serde_json::Value> =
        json_column::read(conn, cell, text);
    let mut roles = std::collections::HashMap::new();
    let mut dropped = Vec::new();
    for (player_id, value) in raw {
        match serde_json::from_value::<PlayerRole>(value) {
            Ok(role) => {
                roles.insert(player_id, role);
            }
            Err(_) => dropped.push(player_id),
        }
    }
    if !dropped.is_empty() {
        dropped.sort();
        let error = format!(
            "roles that did not read, for players: {}",
            dropped.join(", ")
        );
        json_column::quarantine(conn, cell, text, &error);
    }
    roles
}

/// A team's tactics phase settings, read setting by setting: a setting a save from before it does
/// not hold reads as its default. One that is there but does not read also reads as its default,
/// and then the whole cell is kept in unreadable_records (`json_column::quarantine`).
fn read_tactics_phase(conn: &Connection, cell: Cell<'_>, text: &str) -> TacticsPhaseSettings {
    let raw: serde_json::Value = json_column::read(conn, cell, text);
    let mut dropped: Vec<&'static str> = Vec::new();
    let settings = TacticsPhaseSettings {
        build_up_style: phase_setting(&raw, "build_up_style", &mut dropped),
        width: phase_setting(&raw, "width", &mut dropped),
        tempo: phase_setting(&raw, "tempo", &mut dropped),
        defensive_line: phase_setting(&raw, "defensive_line", &mut dropped),
        pressing_intensity: phase_setting(&raw, "pressing_intensity", &mut dropped),
        defensive_shape: phase_setting(&raw, "defensive_shape", &mut dropped),
        marking_style: phase_setting(&raw, "marking_style", &mut dropped),
        counter_press_duration: phase_setting(&raw, "counter_press_duration", &mut dropped),
        break_speed: phase_setting(&raw, "break_speed", &mut dropped),
    };
    if !dropped.is_empty() {
        let error = format!("settings that did not read: {}", dropped.join(", "));
        json_column::quarantine(conn, cell, text, &error);
    }
    settings
}

/// One tactics phase setting: its default when absent, and its default (named in `dropped`) when
/// present but unreadable.
fn phase_setting<T: serde::de::DeserializeOwned + Default>(
    raw: &serde_json::Value,
    name: &'static str,
    dropped: &mut Vec<&'static str>,
) -> T {
    let Some(value) = raw.get(name) else {
        return T::default();
    };
    match serde_json::from_value(value.clone()) {
        Ok(setting) => setting,
        Err(_) => {
            dropped.push(name);
            T::default()
        }
    }
}

/// Load all teams.
pub fn load_all_teams(conn: &Connection) -> Result<Vec<Team>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, short_name, country, football_nation, city, stadium_name, stadium_capacity,
                    finance, manager_id, reputation, wage_budget, transfer_budget,
                    season_income, season_expenses, formation, play_style,
                    training_focus, training_intensity, training_schedule,
                    founded_year, colors_primary, colors_secondary,
                    starting_xi_ids, match_roles, form, history, training_groups, financial_ledger, sponsorship, facilities,
                    COALESCE(media_json, '{}'), COALESCE(kit_pattern, 'Solid'),
                    COALESCE(player_roles_json, '{}'), COALESCE(tactics_phase_json, '{}'),
                    COALESCE(slot_positions_json, '[]'), COALESCE(slot_spots_json, '[]')
             FROM teams",
        )
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let rows = stmt
        .query_map([], |row| row_to_team(conn, row))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let mut teams = Vec::new();
    for row in rows {
        teams.push(row.map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?);
    }
    Ok(teams)
}

/// Load a single team by id.
pub fn load_team(conn: &Connection, id: &str) -> Result<Option<Team>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, short_name, country, football_nation, city, stadium_name, stadium_capacity,
                    finance, manager_id, reputation, wage_budget, transfer_budget,
                    season_income, season_expenses, formation, play_style,
                    training_focus, training_intensity, training_schedule,
                    founded_year, colors_primary, colors_secondary,
                    starting_xi_ids, match_roles, form, history, training_groups, financial_ledger, sponsorship, facilities,
                    COALESCE(media_json, '{}'), COALESCE(kit_pattern, 'Solid'),
                    COALESCE(player_roles_json, '{}'), COALESCE(tactics_phase_json, '{}'),
                    COALESCE(slot_positions_json, '[]'), COALESCE(slot_spots_json, '[]')
             FROM teams WHERE id = ?1",
        )
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let mut rows = stmt
        .query_map(params![id], |row| row_to_team(conn, row))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    match rows.next() {
        Some(Ok(team)) => Ok(Some(team)),
        Some(Err(_)) => Err(GAME_PERSISTENCE_LOAD_ERROR.to_string()),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a stored name no variant has (a newer save's, or damaged)
    /// When it is read
    /// Then it loads as the default this repository names, so the save still opens.
    #[test]
    fn a_team_enum_name_no_variant_has_loads_as_the_default() {
        assert_eq!(parse_play_style("NoSuchStyle"), PlayStyle::Balanced);
        assert_eq!(parse_training_focus("NoSuchFocus"), TrainingFocus::Physical);
        assert_eq!(
            parse_training_intensity("NoSuchIntensity"),
            TrainingIntensity::Medium
        );
        assert_eq!(
            parse_training_schedule("NoSuchSchedule"),
            TrainingSchedule::Balanced
        );
    }
    use crate::game_database::GameDatabase;
    use domain::team::{Facilities, Sponsorship, SponsorshipBonusCriterion, TeamSeasonRecord};
    use rusqlite::Connection;

    /// Pins the stored name of every play style.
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

    /// Given a team whose form column does not parse
    /// When it is loaded
    /// Then its form reads as empty and the text is kept: the same helper serves every table
    #[test]
    fn a_teams_form_that_does_not_parse_is_kept() {
        let db = test_db();
        upsert_team(db.conn(), &sample_team("t-corrupt", "Corrupt FC")).unwrap();
        db.conn()
            .execute(
                "UPDATE teams SET form = '[\"W\", oops' WHERE id = 't-corrupt'",
                [],
            )
            .unwrap();

        let team = load_all_teams(db.conn()).unwrap().remove(0);

        assert!(team.form.is_empty());
        assert_eq!(kept_cells(db.conn())[0].0, "teams");
        assert_eq!(kept_cells(db.conn())[0].2, "form");
    }

    /// Given a team whose stored roles hold one role that does not read beside one that does
    /// When it is loaded
    /// Then the good role reads, the bad one is left out as before, and the whole cell is kept so
    ///      the dropped role can be recovered
    #[test]
    fn a_role_that_does_not_read_keeps_the_whole_cell() {
        let db = test_db();
        let mut team = sample_team("t-roles", "Roles FC");
        team.player_roles
            .insert("p-good".to_string(), PlayerRole::default());
        upsert_team(db.conn(), &team).unwrap();
        let stored: String = db
            .conn()
            .query_row(
                "SELECT player_roles_json FROM teams WHERE id = 't-roles'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let mut roles: serde_json::Value = serde_json::from_str(&stored).unwrap();
        roles["p-bad"] = serde_json::json!("NotARole");
        let corrupt = roles.to_string();
        db.conn()
            .execute(
                "UPDATE teams SET player_roles_json = ?1 WHERE id = 't-roles'",
                [&corrupt],
            )
            .unwrap();

        let loaded = load_all_teams(db.conn()).unwrap().remove(0);

        assert!(loaded.player_roles.contains_key("p-good"));
        assert!(!loaded.player_roles.contains_key("p-bad"));
        let kept = kept_cells(db.conn());
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (kept[0].2.as_str(), kept[0].3.as_str()),
            ("player_roles_json", corrupt.as_str())
        );
    }

    /// Given a team whose tactics phase holds one setting that does not read, and another team
    ///       whose tactics phase lacks a setting (a save from before it)
    /// When both are loaded
    /// Then each unreadable or missing setting reads as its default, and only the unreadable one's
    ///      cell is kept: a missing setting is no loss
    #[test]
    fn a_tactics_setting_that_does_not_read_keeps_the_cell_and_a_missing_one_does_not() {
        let db = test_db();
        upsert_team(db.conn(), &sample_team("t-bad", "Bad FC")).unwrap();
        upsert_team(db.conn(), &sample_team("t-old", "Old FC")).unwrap();
        db.conn()
            .execute(
                "UPDATE teams SET tactics_phase_json = '{\"width\": \"NotAWidth\"}' WHERE id = 't-bad'",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE teams SET tactics_phase_json = '{}' WHERE id = 't-old'",
                [],
            )
            .unwrap();

        let teams = load_all_teams(db.conn()).unwrap();

        assert_eq!(teams.len(), 2);
        let kept = kept_cells(db.conn());
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(
            (kept[0].1.as_str(), kept[0].2.as_str()),
            ("t-bad", "tactics_phase_json")
        );
    }

    #[test]
    fn play_styles_are_stored_by_name() {
        use PlayStyle as S;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                S::Balanced; [
                    ("Balanced", S::Balanced),
                    ("Attacking", S::Attacking),
                    ("Defensive", S::Defensive),
                    ("Possession", S::Possession),
                    ("Counter", S::Counter),
                    ("HighPress", S::HighPress),
                ]
            ),
            |value| value.stored().to_string(),
            parse_play_style,
        );
    }

    /// Pins the stored name of every team training focus.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn team_training_focuses_are_stored_by_name() {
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
            parse_training_focus,
        );
    }

    /// Pins the stored name of every training intensity.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn training_intensities_are_stored_by_name() {
        use TrainingIntensity as I;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                I::Low; [("Low", I::Low), ("Medium", I::Medium), ("High", I::High)]
            ),
            |value| value.stored().to_string(),
            parse_training_intensity,
        );
    }

    /// Pins the stored name of every training schedule.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn training_schedules_are_stored_by_name() {
        use TrainingSchedule as S;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                S::Intense; [
                    ("Intense", S::Intense),
                    ("Balanced", S::Balanced),
                    ("Light", S::Light),
                ]
            ),
            |value| value.stored().to_string(),
            parse_training_schedule,
        );
    }

    fn test_db() -> GameDatabase {
        GameDatabase::open_in_memory().unwrap()
    }

    fn sample_team(id: &str, name: &str) -> Team {
        let mut team = Team::new(
            id.to_string(),
            name.to_string(),
            "TST".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "Test Arena".to_string(),
            50000,
        );
        team.play_style = PlayStyle::Possession;
        team.finance = 5_000_000;
        team.wage_budget = 200_000;
        team.transfer_budget = 500_000;
        team
    }

    #[test]
    fn test_upsert_and_load_team() {
        let db = test_db();
        let team = sample_team("team-001", "London FC");

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.id, "team-001");
        assert_eq!(loaded.name, "London FC");
        assert_eq!(loaded.short_name, "TST");
        assert_eq!(loaded.football_nation, "GB");
        assert_eq!(loaded.play_style, PlayStyle::Possession);
        assert_eq!(loaded.finance, 5_000_000);
        assert_eq!(loaded.stadium_capacity, 50000);
    }

    #[test]
    fn test_load_team_not_found() {
        let db = test_db();
        let loaded = load_team(db.conn(), "nonexistent").unwrap();
        assert!(loaded.is_none());
    }

    #[test]
    fn test_upsert_teams_batch() {
        let db = test_db();
        let teams = vec![
            sample_team("team-001", "London FC"),
            sample_team("team-002", "Manchester City"),
            sample_team("team-003", "Liverpool Athletic"),
        ];

        upsert_teams(db.conn(), &teams).unwrap();
        let all = load_all_teams(db.conn()).unwrap();
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn test_team_colors_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "Red Team");
        team.colors = TeamColors {
            primary: "#ff0000".to_string(),
            secondary: "#00ff00".to_string(),
        };

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.colors.primary, "#ff0000");
        assert_eq!(loaded.colors.secondary, "#00ff00");
    }

    #[test]
    fn test_team_media_logo_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-media", "Media FC");
        team.media.logo = Some("/assets/worlds/test-world/teams/team-media.png".to_string());

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-media").unwrap().unwrap();

        assert_eq!(
            loaded.media.logo.as_deref(),
            Some("/assets/worlds/test-world/teams/team-media.png")
        );
    }

    #[test]
    fn test_team_training_settings_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "Training FC");
        team.training_focus = TrainingFocus::Attacking;
        team.training_intensity = TrainingIntensity::High;
        team.training_schedule = TrainingSchedule::Intense;

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.training_focus, TrainingFocus::Attacking);
        assert_eq!(loaded.training_intensity, TrainingIntensity::High);
        assert_eq!(loaded.training_schedule, TrainingSchedule::Intense);
    }

    #[test]
    fn test_team_history_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "History FC");
        team.history.push(TeamSeasonRecord {
            season: 2025,
            league_position: 3,
            played: 30,
            won: 18,
            drawn: 7,
            lost: 5,
            goals_for: 55,
            goals_against: 30,
            competition_id: String::new(),
        });

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.history[0].season, 2025);
        assert_eq!(loaded.history[0].league_position, 3);
    }

    /// Given a season record that names its league,
    /// When the team is saved and read back from the database,
    /// Then the record still names that league.
    #[test]
    fn a_season_record_keeps_its_competition_through_the_database() {
        let db = test_db();
        let mut team = sample_team("team-001", "History FC");
        team.history.push(TeamSeasonRecord {
            season: 2025,
            league_position: 1,
            played: 30,
            won: 20,
            drawn: 5,
            lost: 5,
            goals_for: 60,
            goals_against: 25,
            competition_id: "eng-div-2".to_string(),
        });

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.history[0].competition_id, "eng-div-2");
    }

    /// Given a save made before season records named their league: the stored history JSON has no
    ///       `competition_id`
    /// When the team is read from that database
    /// Then its history is all still there, with a blank competition, and not silently emptied
    ///      (history is read with `unwrap_or_default`, so a record that failed to parse would erase
    ///      the whole history).
    #[test]
    fn a_save_from_before_records_named_their_league_keeps_its_history() {
        let db = test_db();
        upsert_team(db.conn(), &sample_team("team-001", "Old Save FC")).unwrap();
        let old_history = r#"[{"season":2030,"league_position":1,"played":38,"won":28,"drawn":5,"lost":5,"goals_for":80,"goals_against":30}]"#;
        db.conn()
            .execute(
                "UPDATE teams SET history = ?1 WHERE id = ?2",
                rusqlite::params![old_history, "team-001"],
            )
            .unwrap();

        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.history.len(), 1);
        assert_eq!(loaded.history[0].season, 2030);
        assert_eq!(loaded.history[0].won, 28);
        assert_eq!(loaded.history[0].competition_id, "");
    }

    #[test]
    fn test_team_training_groups_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "Groups FC");
        team.training_groups = vec![
            domain::team::TrainingGroup {
                id: "g1".to_string(),
                name: "Defenders".to_string(),
                focus: TrainingFocus::Defending,
                player_ids: vec!["p1".to_string(), "p2".to_string()],
            },
            domain::team::TrainingGroup {
                id: "g2".to_string(),
                name: "Attackers".to_string(),
                focus: TrainingFocus::Attacking,
                player_ids: vec!["p3".to_string()],
            },
        ];

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.training_groups.len(), 2);
        assert_eq!(loaded.training_groups[0].name, "Defenders");
        assert_eq!(loaded.training_groups[0].focus, TrainingFocus::Defending);
        assert_eq!(loaded.training_groups[0].player_ids.len(), 2);
        assert_eq!(loaded.training_groups[1].name, "Attackers");
        assert_eq!(loaded.training_groups[1].focus, TrainingFocus::Attacking);
    }

    #[test]
    fn test_team_starting_xi_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "XI FC");
        team.starting_xi_ids = vec!["p1".to_string(), "p2".to_string(), "p3".to_string()];

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.starting_xi_ids.len(), 3);
        assert_eq!(loaded.starting_xi_ids[0], "p1");
    }

    #[test]
    fn test_team_match_roles_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "Roles FC");
        team.match_roles = domain::team::MatchRoles {
            captain: Some("p1".to_string()),
            vice_captain: Some("p2".to_string()),
            penalty_taker: Some("p3".to_string()),
            free_kick_taker: Some("p4".to_string()),
            corner_taker: Some("p5".to_string()),
        };

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.match_roles.captain.as_deref(), Some("p1"));
        assert_eq!(loaded.match_roles.vice_captain.as_deref(), Some("p2"));
        assert_eq!(loaded.match_roles.penalty_taker.as_deref(), Some("p3"));
        assert_eq!(loaded.match_roles.free_kick_taker.as_deref(), Some("p4"));
        assert_eq!(loaded.match_roles.corner_taker.as_deref(), Some("p5"));
    }

    #[test]
    fn test_team_sponsorship_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "Sponsor FC");
        team.sponsorship = Some(Sponsorship {
            sponsor_name: "Acme Corp".to_string(),
            base_value: 100_000,
            remaining_weeks: 12,
            bonus_criteria: vec![SponsorshipBonusCriterion::UnbeatenRun {
                required_matches: 3,
                bonus_amount: 25_000,
            }],
        });

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        let sponsorship = loaded
            .sponsorship
            .expect("sponsorship should roundtrip through DB");
        assert_eq!(sponsorship.sponsor_name, "Acme Corp");
        assert_eq!(sponsorship.base_value, 100_000);
        assert_eq!(sponsorship.remaining_weeks, 12);
        assert!(matches!(
            sponsorship.bonus_criteria.as_slice(),
            [SponsorshipBonusCriterion::UnbeatenRun {
                required_matches: 3,
                bonus_amount: 25_000,
            }]
        ));
    }

    #[test]
    fn test_team_facilities_roundtrip() {
        let db = test_db();
        let mut team = sample_team("team-001", "Facilities FC");
        team.facilities = Facilities {
            training: 2,
            medical: 3,
            scouting: 4,
        };

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.facilities.training, 2);
        assert_eq!(loaded.facilities.medical, 3);
        assert_eq!(loaded.facilities.scouting, 4);
    }

    #[test]
    fn test_team_player_roles_roundtrip() {
        use domain::team::PlayerRole;
        let db = test_db();
        let mut team = sample_team("team-001", "Roles FC");
        team.player_roles
            .insert("player-1".to_string(), PlayerRole::PressingForward);
        team.player_roles
            .insert("player-2".to_string(), PlayerRole::Mezzala);

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(
            loaded.player_roles.get("player-1"),
            Some(&PlayerRole::PressingForward)
        );
        assert_eq!(
            loaded.player_roles.get("player-2"),
            Some(&PlayerRole::Mezzala)
        );
        assert_eq!(loaded.player_roles.len(), 2);
    }

    #[test]
    fn test_team_tactics_phase_roundtrip() {
        use domain::team::{BuildUpStyle, DefensiveLine, PressingIntensity, TacticsPhaseSettings};
        let db = test_db();
        let mut team = sample_team("team-001", "Phase FC");
        team.tactics_phase = TacticsPhaseSettings {
            build_up_style: BuildUpStyle::Short,
            defensive_line: DefensiveLine::High,
            pressing_intensity: PressingIntensity::Aggressive,
            ..TacticsPhaseSettings::default()
        };

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert_eq!(loaded.tactics_phase.build_up_style, BuildUpStyle::Short);
        assert_eq!(loaded.tactics_phase.defensive_line, DefensiveLine::High);
        assert_eq!(
            loaded.tactics_phase.pressing_intensity,
            PressingIntensity::Aggressive
        );
    }

    /// Given a team whose manager moved two slots within their lines (a centre midfielder to a
    ///       defensive midfielder, a left back to a left wing-back)
    /// When it is saved and read back by a fresh load
    /// Then the slot positions are as they were saved (a column left out of the INSERT or the SELECT
    ///      would read back empty).
    #[test]
    fn test_team_slot_positions_roundtrip() {
        use domain::player::Position;
        let db = test_db();
        let mut team = sample_team("team-001", "Slots FC");
        team.formation = "4-4-2".to_string();
        team.slot_positions = vec![
            Position::Goalkeeper,
            Position::LeftWingBack,
            Position::CenterBack,
            Position::CenterBack,
            Position::RightBack,
            Position::LeftMidfielder,
            Position::DefensiveMidfielder,
            Position::CentralMidfielder,
            Position::RightMidfielder,
            Position::Striker,
            Position::Striker,
        ];

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();
        let all = load_all_teams(db.conn()).unwrap();

        assert_eq!(loaded.slot_positions, team.slot_positions);
        assert_eq!(all[0].slot_positions, team.slot_positions);
    }

    /// Given a team whose slot positions hold a value that is not a position
    /// When it is loaded
    /// Then it reads as having none (every slot its formation's own), and the cell is kept in
    ///      unreadable_records rather than silently lost.
    #[test]
    fn a_slot_position_list_that_does_not_read_reads_as_none_and_keeps_the_cell() {
        let db = test_db();
        upsert_team(db.conn(), &sample_team("team-001", "Bad FC")).unwrap();
        db.conn()
            .execute(
                "UPDATE teams SET slot_positions_json = '[\"NotAPosition\"]' WHERE id = 'team-001'",
                [],
            )
            .unwrap();

        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert!(loaded.slot_positions.is_empty());
        let kept = kept_cells(db.conn());
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(
            (kept[0].1.as_str(), kept[0].2.as_str()),
            ("team-001", "slot_positions_json")
        );
    }

    /// Given a team whose manager stood two slots somewhere of his own (a full-back pushed up the
    ///       left, a midfielder between the lines) and left the rest where the formation draws them
    /// When it is saved and read back by a fresh load
    /// Then the spots are as they were saved, the unplaced slots still unplaced between them (a
    ///      column left out of the INSERT or the SELECT would read back empty).
    #[test]
    fn test_team_slot_spots_roundtrip() {
        use domain::team::PitchSpot;
        let db = test_db();
        let mut team = sample_team("team-001", "Spots FC");
        team.formation = "4-4-2".to_string();
        team.slot_spots = vec![
            None,
            Some(PitchSpot {
                depth: 41,
                lateral: 9,
            }),
            None,
            None,
            None,
            None,
            Some(PitchSpot {
                depth: 68,
                lateral: 55,
            }),
        ];

        upsert_team(db.conn(), &team).unwrap();
        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();
        let all = load_all_teams(db.conn()).unwrap();

        assert_eq!(loaded.slot_spots, team.slot_spots);
        assert_eq!(all[0].slot_spots, team.slot_spots);
    }

    /// Given a team whose slot spots hold a value that is not a spot
    /// When it is loaded
    /// Then nobody is placed (every slot where its formation draws it), and the cell is kept in
    ///      unreadable_records rather than silently lost.
    #[test]
    fn a_slot_spot_list_that_does_not_read_reads_as_nobody_placed_and_keeps_the_cell() {
        let db = test_db();
        upsert_team(db.conn(), &sample_team("team-001", "Bad FC")).unwrap();
        db.conn()
            .execute(
                "UPDATE teams SET slot_spots_json = '[{\"depth\":\"deep\"}]' WHERE id = 'team-001'",
                [],
            )
            .unwrap();

        let loaded = load_team(db.conn(), "team-001").unwrap().unwrap();

        assert!(loaded.slot_spots.is_empty());
        let kept = kept_cells(db.conn());
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(
            (kept[0].1.as_str(), kept[0].2.as_str()),
            ("team-001", "slot_spots_json")
        );
    }

    #[test]
    fn test_upsert_team_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();
        let team = sample_team("team-001", "London FC");

        let result = upsert_team(&conn, &team);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_WRITE_ERROR);
    }

    #[test]
    fn test_load_team_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();

        let result = load_team(&conn, "team-001");

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_LOAD_ERROR);
    }
}
