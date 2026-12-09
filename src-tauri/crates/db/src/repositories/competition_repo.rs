use crate::json_column::{self, Cell};
use crate::stored_enum::{StoredEnum, stored_enum};
use domain::league::{
    CompetitionRules, CompetitionScope, CompetitionState, CompetitionType, GroupState,
    KnockoutRoundState, StandingEntry,
};
use rusqlite::{Connection, params};

const GAME_PERSISTENCE_LOAD_ERROR: &str = "be.error.gamePersistence.loadFailed";
const GAME_PERSISTENCE_WRITE_ERROR: &str = "be.error.gamePersistence.writeFailed";

stored_enum!(CompetitionType {
    League => "League",
    Cup => "Cup",
    ContinentalClub => "ContinentalClub",
    InternationalClub => "InternationalClub",
    InternationalNation => "InternationalNation",
    FriendlyCup => "FriendlyCup",
});

stored_enum!(CompetitionScope {
    Domestic => "Domestic",
    Regional => "Regional",
    Continental => "Continental",
    International => "International",
});

fn competition_type_to_string(kind: &CompetitionType) -> &'static str {
    kind.stored()
}

fn competition_scope_to_string(scope: &CompetitionScope) -> &'static str {
    scope.stored()
}

/// A name no variant has loads as a league.
fn parse_competition_type(value: &str) -> CompetitionType {
    CompetitionType::from_stored(value).unwrap_or(CompetitionType::League)
}

/// A name no variant has loads as a domestic competition.
fn parse_competition_scope(value: &str) -> CompetitionScope {
    CompetitionScope::from_stored(value).unwrap_or(CompetitionScope::Domestic)
}

pub fn replace_competitions(
    conn: &Connection,
    competitions: &[CompetitionState],
) -> Result<(), String> {
    conn.execute("DELETE FROM competitions", [])
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;

    for competition in competitions {
        let required_region_ids_json = serde_json::to_string(&competition.required_region_ids)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let participant_ids_json = serde_json::to_string(&competition.participant_ids)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let rules_json = serde_json::to_string(&competition.rules)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let fixtures_json = serde_json::to_string(&competition.fixtures)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let standings_json = serde_json::to_string(&competition.standings)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let groups_json = serde_json::to_string(&competition.groups)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let knockout_rounds_json = serde_json::to_string(&competition.knockout_rounds)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let transfer_log_json = serde_json::to_string(&competition.transfer_log)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let transfer_rumours_json = serde_json::to_string(&competition.transfer_rumours)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
        let berths_json = serde_json::to_string(&competition.berths)
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;

        let calendar_json = competition
            .calendar
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;

        conn.execute(
            "INSERT INTO competitions (id, name, kind, scope, season, region_id, country_id, required_region_ids_json, participant_ids_json, rules_json, fixtures_json, standings_json, groups_json, knockout_rounds_json, transfer_log_json, transfer_rumours_json, priority, berths_json, season_start_month, season_start_day, calendar_json, name_key, logo)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23)",
            params![
                competition.id,
                competition.name,
                competition_type_to_string(&competition.kind),
                competition_scope_to_string(&competition.scope),
                competition.season,
                competition.region_id,
                competition.country_id,
                required_region_ids_json,
                participant_ids_json,
                rules_json,
                fixtures_json,
                standings_json,
                groups_json,
                knockout_rounds_json,
                transfer_log_json,
                transfer_rumours_json,
                competition.priority,
                berths_json,
                competition.season_start_month as i64,
                competition.season_start_day as i64,
                calendar_json,
                competition.name_key,
                competition.logo,
            ],
        )
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    }

    Ok(())
}

pub fn load_competitions(conn: &Connection) -> Result<Vec<CompetitionState>, String> {
    let mut stmt = match conn.prepare(
        "SELECT id, name, kind, scope, season, region_id, country_id, required_region_ids_json, participant_ids_json, rules_json, fixtures_json, standings_json, groups_json, knockout_rounds_json, transfer_log_json, transfer_rumours_json, priority, berths_json, season_start_month, season_start_day, calendar_json, name_key, logo
         FROM competitions
         ORDER BY priority ASC, season DESC, name ASC",
    ) {
        Ok(stmt) => stmt,
        Err(_) => return Ok(Vec::new()),
    };

    let rows = stmt
        .query_map([], |row| {
            let id: String = row.get(0)?;
            // A JSON column that does not parse reads as its default and is kept in
            // unreadable_records, never silently lost (`json_column`).
            let cell = |column: &'static str| Cell::new("competitions", &id, column);
            let required_region_ids_json: String = row.get(7)?;
            let participant_ids_json: String = row.get(8)?;
            let rules_json: String = row.get(9)?;
            let fixtures_json: String = row.get(10)?;
            let standings_json: String = row.get(11)?;
            let groups_json: String = row.get(12)?;
            let knockout_rounds_json: String = row.get(13)?;
            let transfer_log_json: String = row.get(14)?;
            let transfer_rumours_json: String = row.get(15)?;
            let berths_json: String = row.get(17)?;

            Ok(CompetitionState {
                calendar:
                    row.get::<_, Option<String>>(20)?
                        .map(|raw| {
                            serde_json::from_str::<
                                Option<domain::competition_calendar::CalendarMetadata>,
                            >(&raw)
                        })
                        .transpose()
                        .map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                20,
                                rusqlite::types::Type::Text,
                                Box::new(error),
                            )
                        })?
                        .flatten(),
                id: id.clone(),
                name: row.get(1)?,
                kind: parse_competition_type(&row.get::<_, String>(2)?),
                scope: parse_competition_scope(&row.get::<_, String>(3)?),
                season: row.get(4)?,
                region_id: row.get(5)?,
                country_id: row.get(6)?,
                required_region_ids: json_column::read(
                    conn,
                    cell("required_region_ids_json"),
                    &required_region_ids_json,
                ),
                participant_ids: json_column::read(
                    conn,
                    cell("participant_ids_json"),
                    &participant_ids_json,
                ),
                rules: json_column::read::<CompetitionRules>(conn, cell("rules_json"), &rules_json),
                fixtures: super::stored_fixtures::parse_fixtures(10, &fixtures_json)?,
                standings: json_column::read::<Vec<StandingEntry>>(
                    conn,
                    cell("standings_json"),
                    &standings_json,
                ),
                groups: json_column::read::<Vec<GroupState>>(
                    conn,
                    cell("groups_json"),
                    &groups_json,
                ),
                knockout_rounds: json_column::read::<Vec<KnockoutRoundState>>(
                    conn,
                    cell("knockout_rounds_json"),
                    &knockout_rounds_json,
                ),
                transfer_log: json_column::read(
                    conn,
                    cell("transfer_log_json"),
                    &transfer_log_json,
                ),
                transfer_rumours: json_column::read(
                    conn,
                    cell("transfer_rumours_json"),
                    &transfer_rumours_json,
                ),
                priority: row.get::<_, i64>(16).unwrap_or_default() as u32,
                berths: json_column::read(conn, cell("berths_json"), &berths_json),
                season_start_month: row.get::<_, i64>(18).unwrap_or(8) as u8,
                season_start_day: row.get::<_, i64>(19).unwrap_or(1) as u8,
                name_key: row.get(21)?,
                logo: row.get(22)?,
            })
        })
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let mut competitions = Vec::new();
    for row in rows {
        let mut competition = row.map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;
        ofm_core::calendar_identity::ensure_competition_calendar(&mut competition);
        competitions.push(competition);
    }
    Ok(competitions)
}

/// A load backfill must reach disk even when every other repair is already settled.
pub(crate) fn needs_calendar_backfill(conn: &Connection) -> Result<bool, String> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM competitions WHERE calendar_json IS NULL OR trim(calendar_json) = 'null') OR (NOT EXISTS(SELECT 1 FROM competitions) AND EXISTS(SELECT 1 FROM league))", [], |row| row.get(0))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a stored name no variant has (a newer save's, or damaged)
    /// When it is read
    /// Then it loads as the default this repository names, so the save still opens.
    #[test]
    fn a_competition_name_no_variant_has_loads_as_the_default() {
        assert_eq!(
            parse_competition_type("NoSuchType"),
            CompetitionType::League
        );
        assert_eq!(
            parse_competition_scope("NoSuchScope"),
            CompetitionScope::Domestic
        );
    }
    use crate::game_database::GameDatabase;
    use domain::league::League;

    /// Given a competition whose stored fixtures are corrupt, when competitions are loaded, then the
    /// load fails with the translated error and never returns the competition with no fixtures.
    #[test]
    fn corrupt_stored_fixtures_fail_the_load_instead_of_emptying_the_competition() {
        let db = GameDatabase::open_in_memory().unwrap();
        let league = League::new(
            "league-1".into(),
            "League".into(),
            2033,
            &["a".into(), "b".into()],
        );
        replace_competitions(db.conn(), &[league]).unwrap();
        for corrupt in ["{not json", r#"[{"postponement":{"reason":"CupTie"}}]"#] {
            db.conn()
                .execute("UPDATE competitions SET fixtures_json = ?1", [corrupt])
                .unwrap();
            assert_eq!(
                load_competitions(db.conn()).unwrap_err(),
                "be.error.gamePersistence.loadFailed",
                "{corrupt}"
            );
        }
    }

    fn competition_named(id: &str, name_key: Option<&str>) -> League {
        let mut competition = League::new(
            id.into(),
            "Authored name".into(),
            2033,
            &["a".into(), "b".into()],
        );
        competition.name_key = name_key.map(str::to_owned);
        competition
    }

    fn stored_name_key(db: &GameDatabase, id: &str) -> Option<String> {
        db.conn()
            .query_row(
                "SELECT name_key FROM competitions WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .expect("the competitions table must have a name_key column")
    }

    /// Given generated league and cup name keys, when the competitions are saved, then the .db
    /// holds each key and a reload returns it.
    #[test]
    fn generated_league_and_cup_keep_their_name_keys() {
        let db = GameDatabase::open_in_memory().unwrap();
        let league = competition_named("league-1", Some("tournaments.competitions.league"));
        let cup = competition_named("cup-1", Some("tournaments.competitions.nationalCup"));
        replace_competitions(db.conn(), &[league, cup]).unwrap();

        assert_eq!(
            stored_name_key(&db, "league-1").as_deref(),
            Some("tournaments.competitions.league")
        );
        assert_eq!(
            stored_name_key(&db, "cup-1").as_deref(),
            Some("tournaments.competitions.nationalCup")
        );
        let loaded = load_competitions(db.conn()).unwrap();
        let key_of = |id: &str| {
            loaded
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| c.name_key.clone())
        };
        assert_eq!(
            key_of("league-1").as_deref(),
            Some("tournaments.competitions.league")
        );
        assert_eq!(
            key_of("cup-1").as_deref(),
            Some("tournaments.competitions.nationalCup")
        );
    }

    /// Given a package competition with only a name, when saved and loaded, then it stays without a key.
    #[test]
    fn a_package_competition_without_a_name_key_stays_without_one() {
        let db = GameDatabase::open_in_memory().unwrap();
        replace_competitions(db.conn(), &[competition_named("pkg-league", None)]).unwrap();
        assert_eq!(stored_name_key(&db, "pkg-league"), None);
        assert_eq!(load_competitions(db.conn()).unwrap()[0].name_key, None);
    }

    /// Given World Cup competitions with their live keys, when saved and loaded, then each keeps its key.
    #[test]
    fn world_cup_competitions_keep_the_key_they_had_live() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut finals = competition_named("finals-1", Some("tournaments.competitions.worldCup"));
        finals.kind = CompetitionType::InternationalNation;
        replace_competitions(
            db.conn(),
            &[
                competition_named(
                    "world-cup-qualifying-2026",
                    Some("tournaments.competitions.worldCupQualifying"),
                ),
                competition_named(
                    "world-cup-playoff-2026",
                    Some("tournaments.competitions.worldCupPlayoff"),
                ),
                finals,
            ],
        )
        .unwrap();
        let mut loaded: Vec<_> = load_competitions(db.conn())
            .unwrap()
            .into_iter()
            .map(|c| (c.id, c.name_key))
            .collect();
        loaded.sort();
        assert_eq!(
            loaded,
            vec![
                (
                    "finals-1".to_string(),
                    Some("tournaments.competitions.worldCup".to_string())
                ),
                (
                    "world-cup-playoff-2026".to_string(),
                    Some("tournaments.competitions.worldCupPlayoff".to_string())
                ),
                (
                    "world-cup-qualifying-2026".to_string(),
                    Some("tournaments.competitions.worldCupQualifying".to_string())
                ),
            ]
        );
    }

    /// Given a World Cup-shaped row stored with a key the old id derivation would not produce,
    /// when loaded, then the stored key is returned unchanged.
    #[test]
    fn a_stored_key_is_never_replaced_by_a_derived_one() {
        let db = GameDatabase::open_in_memory().unwrap();
        replace_competitions(
            db.conn(),
            &[competition_named(
                "world-cup-qualifying-2026",
                Some("custom.package.qualifying"),
            )],
        )
        .unwrap();
        let loaded = load_competitions(db.conn()).unwrap();
        assert_eq!(
            loaded[0].name_key.as_deref(),
            Some("custom.package.qualifying")
        );
    }

    /// Given a package competition of kind InternationalNation authored with only a name,
    /// when saved and loaded, then it stays without a key instead of becoming "World Cup".
    #[test]
    fn a_package_international_competition_stays_without_a_name_key() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut authored = competition_named("pkg-nations-cup", None);
        authored.kind = CompetitionType::InternationalNation;
        replace_competitions(db.conn(), &[authored]).unwrap();
        assert_eq!(stored_name_key(&db, "pkg-nations-cup"), None);
        assert_eq!(load_competitions(db.conn()).unwrap()[0].name_key, None);
    }

    /// Pins the stored name of every competition type.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn competition_types_are_stored_by_name() {
        use CompetitionType as T;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                T::League; [
                    ("League", T::League),
                    ("Cup", T::Cup),
                    ("ContinentalClub", T::ContinentalClub),
                    ("InternationalClub", T::InternationalClub),
                    ("InternationalNation", T::InternationalNation),
                    ("FriendlyCup", T::FriendlyCup),
                ]
            ),
            |value| competition_type_to_string(value).to_string(),
            parse_competition_type,
        );
    }

    /// Pins the stored name of every competition scope.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn competition_scopes_are_stored_by_name() {
        use CompetitionScope as S;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                S::Domestic; [
                    ("Domestic", S::Domestic),
                    ("Regional", S::Regional),
                    ("Continental", S::Continental),
                    ("International", S::International),
                ]
            ),
            |value| competition_scope_to_string(value).to_string(),
            parse_competition_scope,
        );
    }

    fn division(id: &str, priority: u32, clubs: &[&str]) -> CompetitionState {
        let team_ids: Vec<String> = clubs.iter().map(|club| club.to_string()).collect();
        let mut league = League::new(id.to_string(), id.to_string(), 2035, &team_ids);
        league.priority = priority;
        league.country_id = Some("ENG".to_string());
        league
    }

    /// Promotion and relegation are written back as nothing but a new
    /// `participant_ids` list, so this column is the whole of what a rollover
    /// persists. It is stored as JSON in a hand-written positional INSERT,
    /// which is exactly the shape that loses a field silently.
    #[test]
    fn a_promoted_roster_survives_a_round_trip() {
        let database = GameDatabase::open_in_memory().expect("an in-memory database");
        let connection = database.conn();

        let mut first = division("eng-d1", 0, &["a1", "a2", "a3", "a4"]);
        let mut second = division("eng-d2", 1, &["b1", "b2", "b3", "b4"]);
        replace_competitions(connection, &[first.clone(), second.clone()])
            .expect("the initial write");

        // The rollover swaps a club each way and writes the whole set again.
        first.participant_ids = vec![
            "a1".to_string(),
            "a2".to_string(),
            "a3".to_string(),
            "b1".to_string(),
        ];
        second.participant_ids = vec![
            "b2".to_string(),
            "b3".to_string(),
            "b4".to_string(),
            "a4".to_string(),
        ];
        replace_competitions(connection, &[first.clone(), second.clone()])
            .expect("the rollover write");

        let loaded = load_competitions(connection).expect("the reload");
        let by_id = |id: &str| {
            loaded
                .iter()
                .find(|competition| competition.id == id)
                .unwrap_or_else(|| panic!("{id} should have been stored"))
        };
        assert_eq!(by_id("eng-d1").participant_ids, first.participant_ids);
        assert_eq!(by_id("eng-d2").participant_ids, second.participant_ids);
        assert_eq!(by_id("eng-d1").priority, 0, "tier rank must survive too");
        assert_eq!(by_id("eng-d2").priority, 1);
    }

    /// Given a competition carrying an authored badge
    /// When it is written and read back
    /// Then the logo survives the positional round trip, like every other column.
    #[test]
    fn an_authored_logo_survives_a_round_trip() {
        let database = GameDatabase::open_in_memory().expect("an in-memory database");
        let connection = database.conn();

        let mut competition = division("eng-d1", 0, &["a1", "a2"]);
        competition.logo = Some("pkg/assets/images/league.png".to_string());
        replace_competitions(connection, &[competition.clone()]).expect("the write");

        let loaded = load_competitions(connection).expect("the reload");
        assert_eq!(loaded[0].logo, competition.logo);
    }

    /// A competition retired at rollover — a World Cup edition, a cup that no
    /// longer exists — must not come back on the next load. `replace_` is a
    /// delete-then-insert, and this is what says so.
    #[test]
    fn a_retired_competition_does_not_come_back() {
        let database = GameDatabase::open_in_memory().expect("an in-memory database");
        let connection = database.conn();

        let keep = division("eng-d1", 0, &["a1", "a2"]);
        let retire = division("world-cup-2038", 9, &["a1", "a2"]);
        replace_competitions(connection, &[keep.clone(), retire]).expect("the initial write");
        assert_eq!(load_competitions(connection).expect("reload").len(), 2);

        replace_competitions(connection, &[keep]).expect("the rollover write");

        let loaded = load_competitions(connection).expect("the reload");
        assert_eq!(loaded.len(), 1, "the retired edition is gone: {loaded:?}");
        assert_eq!(loaded[0].id, "eng-d1");
    }
    #[test]
    fn authored_group_size_survives_sqlite_and_next_season() {
        use chrono::TimeZone;
        let database = GameDatabase::open_in_memory().unwrap();
        let connection = database.conn();
        let ids: Vec<String> = (0..8).map(|i| format!("club-{i}")).collect();
        let start = chrono::Utc.with_ymd_and_hms(2031, 8, 1, 0, 0, 0).unwrap();
        let definition: ofm_core::generator::CompetitionDefinition = serde_json::from_value(
            serde_json::json!({"id":"authored-cup", "name":"Authored Cup", "type":"Cup", "scope":"Domestic",
                "format":{"kind":"GroupAndKnockout","groupSize":2}, "participants":{"explicit":ids}})
        ).unwrap();
        let cup =
            ofm_core::generator::build_explicit_competition(&definition, 2031, start).unwrap();
        replace_competitions(connection, &[cup]).unwrap();
        let stored: String = connection
            .query_row("SELECT rules_json FROM competitions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stored).unwrap()["group_size"],
            2
        );
        let mut loaded = load_competitions(connection).unwrap().remove(0);
        assert_eq!(
            serde_json::to_value(&loaded.rules).unwrap()["group_size"],
            2
        );
        ofm_core::group_stage::regenerate_for_season(
            &mut loaded,
            2032,
            start + chrono::Duration::days(366),
        );
        assert_eq!(loaded.groups.len(), 4);
        assert!(loaded.groups.iter().all(|group| group.team_ids.len() == 2));
        assert_eq!(loaded.fixtures.len(), 8);
        replace_competitions(connection, &[loaded]).unwrap();
        let loaded = load_competitions(connection).unwrap().remove(0);
        assert_eq!(loaded.season, 2032);
        assert_eq!(loaded.groups.len(), 4);

        // A shipped rules_json without the new field keeps the old shape.
        let mut old_rules: serde_json::Value = serde_json::from_str(&stored).unwrap();
        old_rules.as_object_mut().unwrap().remove("group_size");
        connection
            .execute(
                "UPDATE competitions SET rules_json = ?1",
                [old_rules.to_string()],
            )
            .unwrap();
        let mut legacy = load_competitions(connection).unwrap().remove(0);
        assert_eq!(
            serde_json::to_value(&legacy.rules).unwrap()["group_size"],
            4
        );
        ofm_core::group_stage::regenerate_for_season(&mut legacy, 2033, start);
        assert_eq!(legacy.groups.len(), 2);
        assert_eq!(legacy.fixtures.len(), 24);
    }
    fn calendar_sample() -> League {
        let raw = serde_json::json!({"id":"authored","name":"Authored","season":2033,
            "calendar":{"definition_id":"authored","edition_basis":{"kind":"calendarYear"},
              "league_legs":1,"matchday_gap_days":7,
              "season":{"division":{"familyId":"ar-league","tier":1,"phase":"closing"},"windowEnd":{"month":1,"day":31}}}});
        let mut league: League = serde_json::from_value(raw).unwrap();
        league.participant_ids = vec!["a".into(), "b".into()];
        league.fixtures = legacy_division(2033, "2033-07-01").fixtures;
        for fixture in &mut league.fixtures {
            fixture.competition_id = league.id.clone();
        }
        league.fixtures[0].status = domain::league::FixtureStatus::Completed;
        league.fixtures[0].result = Some(domain::league::MatchResult {
            home_goals: 3,
            away_goals: 1,
            ..Default::default()
        });
        league
    }
    #[test]
    fn sqlite_calendar_metadata_survives_replace_and_reload() {
        let db = GameDatabase::open_in_memory().unwrap();
        for _ in 0..2 {
            let original = calendar_sample();
            let original_fixtures = serde_json::to_value(&original.fixtures).unwrap();
            let original_calendar = serde_json::to_value(&original.calendar).unwrap();
            replace_competitions(db.conn(), &[original]).unwrap();
            let loaded = load_competitions(db.conn()).unwrap();
            let value = serde_json::to_value(&loaded[0]).unwrap();
            assert_eq!(value["fixtures"], original_fixtures);
            assert_eq!(value["calendar"], original_calendar);
            assert_eq!(value["calendar"]["league_legs"], 1);
            assert_eq!(value["calendar"]["season"]["division"]["phase"], "closing");
        }
    }
    /// Given a competition's league result judged against what each side was expected to take
    /// When the competitions are replaced and loaded back
    /// Then the expectation comes back whole (#1509)
    #[test]
    fn a_competition_results_expected_points_survive_a_save() {
        let db = GameDatabase::open_in_memory().unwrap();
        let mut competition = calendar_sample();
        let expected = domain::league::ExpectedPoints {
            home: 2.012,
            away: 0.744,
            home_stint: Some(3),
            away_stint: None,
        };
        competition.fixtures[0]
            .result
            .as_mut()
            .unwrap()
            .expected_points = Some(expected.clone());

        replace_competitions(db.conn(), &[competition]).unwrap();
        let loaded = load_competitions(db.conn()).unwrap();

        assert_eq!(
            loaded[0].fixtures[0]
                .result
                .as_ref()
                .unwrap()
                .expected_points,
            Some(expected)
        );
    }
    /// Given tip-era SQLite JSON, when loaded and replaced, then the ordinal survives the rename.
    #[test]
    fn sqlite_tip_ordinal_alias_survives_reload_and_replacement() {
        let db = GameDatabase::open_in_memory().unwrap();
        let original = calendar_sample();
        let fixtures = serde_json::to_value(&original.fixtures).unwrap();
        let mut calendar = serde_json::to_value(&original.calendar).unwrap();
        calendar["edition_basis"] = serde_json::json!({
            "kind": "legacyOrdinal", "first_season": 6, "opener_year": 2031
        });
        replace_competitions(db.conn(), &[original]).unwrap();
        db.conn()
            .execute(
                "UPDATE competitions SET calendar_json = ?1",
                [calendar.to_string()],
            )
            .unwrap();

        let loaded = load_competitions(db.conn()).unwrap();
        let expected = serde_json::json!({
            "kind": "legacyOrdinal", "season_at_opener": 6, "opener_year": 2031
        });
        assert_eq!(
            serde_json::to_value(&loaded[0].calendar).unwrap()["edition_basis"],
            expected
        );
        replace_competitions(db.conn(), &loaded).unwrap();
        let stored: String = db
            .conn()
            .query_row("SELECT calendar_json FROM competitions", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stored).unwrap()["edition_basis"],
            expected
        );
        let reloaded = load_competitions(db.conn()).unwrap();
        assert_eq!(
            serde_json::to_value(&reloaded[0].calendar).unwrap()["edition_basis"],
            expected
        );
        assert_eq!(
            serde_json::to_value(&reloaded[0].fixtures).unwrap(),
            fixtures
        );
        assert_eq!(
            reloaded[0].calendar.as_ref().unwrap().definition_id,
            "authored"
        );
    }

    fn legacy_division(season: u32, date: &str) -> League {
        let mut league = League::new(
            "legacy".into(),
            "Apertura".into(),
            season,
            &["a".into(), "b".into()],
        );
        league.fixtures = ofm_core::schedule::build_round_robin_fixtures(
            &league.id,
            &league.participant_ids,
            chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc(),
            domain::league::FixtureCompetition::League,
        );
        league
    }
    #[test]
    fn legacy_ordinal_uses_verified_opener_provenance() {
        let db = GameDatabase::open_in_memory().unwrap();
        for (date, month, day, year) in [
            ("2030-08-01", 8, 1, 2030),
            ("2033-02-28", 2, 29, 2033),
            ("2032-02-29", 2, 29, 2032),
        ] {
            let mut league = legacy_division(5, date);
            league.season_start_month = month;
            league.season_start_day = day;
            let mut friendly = league.fixtures[0].clone();
            friendly.id = "preseason".into();
            friendly.date = "2029-01-01".into();
            friendly.competition = domain::league::FixtureCompetition::Friendly;
            league.fixtures.push(friendly);
            let fixtures = serde_json::to_value(&league.fixtures).unwrap();
            replace_competitions(db.conn(), &[league]).unwrap();
            let loaded = load_competitions(db.conn()).unwrap();
            let value = serde_json::to_value(&loaded[0]).unwrap();
            assert_eq!(
                value["calendar"]["edition_basis"],
                serde_json::json!({"kind":"legacyOrdinal","season_at_opener":5,"opener_year":year})
            );
            assert_eq!(loaded[0].season, 5);
            assert_eq!(serde_json::to_value(&loaded[0].fixtures).unwrap(), fixtures);
        }
    }
    fn basis_after_load(league: League) -> serde_json::Value {
        let db = GameDatabase::open_in_memory().unwrap();
        replace_competitions(db.conn(), &[league]).unwrap();
        let loaded = load_competitions(db.conn()).unwrap();
        serde_json::to_value(&loaded[0]).unwrap()["calendar"]["edition_basis"].clone()
    }

    fn with_extra_fixture(
        mut league: League,
        competition: domain::league::FixtureCompetition,
        date: &str,
    ) -> League {
        let mut extra = league.fixtures[0].clone();
        extra.id = "extra".into();
        extra.date = date.into();
        extra.competition = competition;
        league.fixtures.push(extra);
        league
    }

    /// Given an old save with no stored calendar whose season opens on its authored date, and a
    /// friendly-cup tie and a preseason-tournament match dated before it,
    /// when it is loaded,
    /// then the opener is the first competitive match, so the ordinal is verified.
    #[test]
    fn a_friendly_cup_or_preseason_match_before_the_opener_does_not_hide_it() {
        use domain::league::FixtureCompetition::{FriendlyCup, PreseasonTournament};
        for competition in [FriendlyCup, PreseasonTournament] {
            let league = with_extra_fixture(
                legacy_division(5, "2030-08-01"),
                competition.clone(),
                "2030-07-20",
            );

            assert_eq!(
                basis_after_load(league),
                serde_json::json!({"kind":"legacyOrdinal","season_at_opener":5,"opener_year":2030}),
                "{competition:?}"
            );
        }
    }

    /// Given an old save whose first competitive match is not on the authored date, and a
    /// preseason-tournament match that is,
    /// when it is loaded,
    /// then the preseason match does not verify the opener: the basis stays unresolved.
    #[test]
    fn a_preseason_match_on_the_authored_date_does_not_verify_the_opener() {
        use domain::league::FixtureCompetition::{FriendlyCup, PreseasonTournament};
        for competition in [FriendlyCup, PreseasonTournament] {
            let league = with_extra_fixture(
                legacy_division(5, "2030-08-15"),
                competition.clone(),
                "2030-08-01",
            );

            assert_eq!(
                basis_after_load(league),
                serde_json::json!({"kind":"unresolved"}),
                "{competition:?}"
            );
        }
    }

    /// Given a save that already stored its basis, as every save loaded since the calendar was
    /// added has,
    /// when it is loaded again,
    /// then the stored basis stands, whatever the fixtures would now verify.
    #[test]
    fn a_stored_basis_is_never_recomputed_from_the_fixtures() {
        let db = GameDatabase::open_in_memory().unwrap();
        let league = with_extra_fixture(
            legacy_division(5, "2030-08-01"),
            domain::league::FixtureCompetition::PreseasonTournament,
            "2030-07-20",
        );
        replace_competitions(db.conn(), &[league]).unwrap();
        let mut loaded = load_competitions(db.conn()).unwrap();
        loaded[0].calendar.as_mut().unwrap().edition_basis =
            domain::competition_calendar::EditionBasis::Unresolved;
        replace_competitions(db.conn(), &loaded).unwrap();

        let reloaded = load_competitions(db.conn()).unwrap();

        assert_eq!(
            serde_json::to_value(&reloaded[0]).unwrap()["calendar"]["edition_basis"],
            serde_json::json!({"kind":"unresolved"})
        );
    }

    #[test]
    fn ambiguous_legacy_edition_is_recorded_as_unresolved() {
        let db = GameDatabase::open_in_memory().unwrap();
        for date in ["2030-05-16", "2030-08-01"] {
            let mut league = legacy_division(5, date);
            if date.ends_with("08-01") {
                league.fixtures[0].date = "broken".into();
            }
            replace_competitions(db.conn(), &[league]).unwrap();
            let loaded = load_competitions(db.conn()).unwrap();
            assert_eq!(
                serde_json::to_value(&loaded[0]).unwrap()["calendar"]["edition_basis"],
                serde_json::json!({"kind":"unresolved"})
            );
        }
    }
    #[test]
    fn legacy_same_roster_does_not_invent_phase_identity() {
        let db = GameDatabase::open_in_memory().unwrap();
        let a = legacy_division(2033, "2033-08-01");
        let mut b = a.clone();
        b.id = "clausura".into();
        b.name = "Clausura".into();
        replace_competitions(db.conn(), &[a, b]).unwrap();
        let loaded = load_competitions(db.conn()).unwrap();
        for league in loaded {
            let value = serde_json::to_value(&league).unwrap();
            assert_eq!(value["calendar"]["definition_id"], league.id);
            assert!(value["calendar"]["season"]["division"].is_null());
        }
    }
    #[test]
    fn corrupt_calendar_metadata_is_not_silently_discarded() {
        let db = GameDatabase::open_in_memory().unwrap();
        replace_competitions(db.conn(), &[calendar_sample()]).unwrap();
        db.conn()
            .execute("UPDATE competitions SET calendar_json = '{broken'", [])
            .unwrap();
        assert_eq!(
            load_competitions(db.conn()).unwrap_err(),
            "be.error.gamePersistence.loadFailed"
        );
    }
}
