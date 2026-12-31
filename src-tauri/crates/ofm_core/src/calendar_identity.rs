//! Durable calendar identity, separate from scheduling and edition renewal.

use crate::generator::CompetitionDefinition;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use domain::competition_calendar::{CalendarMetadata, EditionBasis, SeasonPhase};
use domain::league::{CompetitionFormat, CompetitionScope, League};

pub(crate) fn invalid_definition_calendar(def: &CompetitionDefinition) -> bool {
    let Some(calendar) = &def.calendar else {
        return false;
    };
    let invalid_end = calendar.window_end.is_some_and(|end| {
        NaiveDate::from_ymd_opt(2000, end.month.into(), end.day.into()).is_none()
    });
    let invalid_division = calendar.division.as_ref().is_some_and(|division| {
        division.family_id.trim().is_empty()
            || division.tier == 0
            || def.format.kind != CompetitionFormat::LeagueTable
            || def.scope != CompetitionScope::Domestic
            || def
                .country_id
                .as_ref()
                .is_none_or(|country| country.trim().is_empty())
            || (division.phase != SeasonPhase::Annual && calendar.window_end.is_none())
    });
    invalid_end || invalid_division
}

fn calendar_year(season: u32) -> bool {
    (1000..=9999).contains(&season)
}

fn ordinal_counter(season: u32) -> bool {
    (1..1000).contains(&season)
}

fn generated_edition_basis(season: u32, opener_year: i32) -> EditionBasis {
    if calendar_year(season) {
        EditionBasis::CalendarYear
    } else if ordinal_counter(season) {
        EditionBasis::LegacyOrdinal {
            season_at_opener: season,
            opener_year,
        }
    } else {
        EditionBasis::Unresolved
    }
}

/// Existing writers can convert a saved counter to a calendar-year label. Record
/// their positive generation event without altering their scheduling decisions.
pub(crate) fn record_regenerated_calendar(league: &mut League, start: domain::date::Day) {
    if let Some(calendar) = &mut league.calendar {
        calendar.edition_basis = generated_edition_basis(league.season, start.year());
    }
}

pub(crate) fn attach_definition_calendar(
    league: &mut League,
    def: &CompetitionDefinition,
    start: DateTime<Utc>,
) {
    league.calendar = Some(CalendarMetadata {
        definition_id: def.id.clone(),
        edition_basis: generated_edition_basis(league.season, start.year()),
        league_legs: (def.format.kind == CompetitionFormat::LeagueTable)
            .then(|| def.format.league_table_legs()),
        matchday_gap_days: (def.format.kind == CompetitionFormat::LeagueTable)
            .then_some(crate::schedule::LEAGUE_MATCHDAY_GAP_DAYS),
        season: def.calendar.clone().unwrap_or_default(),
    });
}

/// Gives a competition the calendar metadata it is missing. Called by creation routes
/// (World Cup staging) and by the load path for older saves, so both agree.
/// Adopts only provenance supported by the saved edition, never by today's clock,
/// display names, club overlap or a guess about the old authoring format.
/// Returns whether data changed, for persistence callers.
pub fn ensure_competition_calendar(league: &mut League) -> bool {
    if league.calendar.is_some() {
        return false;
    }
    let basis = if calendar_year(league.season) {
        EditionBasis::CalendarYear
    } else {
        verified_ordinal_basis(league).unwrap_or_default()
    };
    league.calendar = Some(CalendarMetadata {
        definition_id: league.id.clone(),
        edition_basis: basis,
        league_legs: proven_single_round_robin(league).then_some(1),
        ..Default::default()
    });
    true
}

/// Whether a league table's saved edition proves it was authored as a single round robin: its
/// league fixtures, generated all at once with the edition, number exactly one leg's worth. A save
/// from between authored legs (13 Jun 2026) and stored ones (1 Oct 2026) needs this, or a
/// `legs: 1` league never completes (#1177). Anything else stays unknown, which schedules and
/// counts as the double round robin every older league was.
fn proven_single_round_robin(league: &League) -> bool {
    if league.rules.format != CompetitionFormat::LeagueTable {
        return false;
    }
    let clubs = league.standings.len();
    let league_fixtures = league
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
        .count();
    clubs >= 2 && league_fixtures == clubs * (clubs - 1) / 2
}

/// The opener is the first match played for something: a friendly, a friendly cup or a preseason
/// tournament can be dated before it, or on the authored date while the league opens later.
/// Only reached for a competition with no stored calendar; a stored basis is never recomputed.
fn verified_ordinal_basis(league: &League) -> Option<EditionBasis> {
    if !ordinal_counter(league.season) {
        return None;
    }
    let dates = league
        .fixtures
        .iter()
        .filter(|fixture| fixture.is_competitive())
        .map(|fixture| NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d"))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let opener = dates.into_iter().min()?;
    // Reject invalid authored values rather than treating their broad runtime clamp
    // as provenance. A valid leap-day opener uses the existing calendar helper.
    NaiveDate::from_ymd_opt(
        2000,
        league.season_start_month.into(),
        league.season_start_day.into(),
    )?;
    let year_start = NaiveDate::from_ymd_opt(opener.year(), 1, 1)?
        .and_hms_opt(0, 0, 0)?
        .and_utc();
    let authored = crate::generator::next_season_start(
        year_start,
        league.season_start_month,
        league.season_start_day,
    )
    .date_naive();
    (opener == authored).then_some(EditionBasis::LegacyOrdinal {
        season_at_opener: league.season,
        opener_year: opener.year(),
    })
}

#[cfg(test)]
mod tests {
    use crate::generator::{CompetitionDefinition, build_explicit_competition};
    use chrono::{TimeZone, Utc};
    use domain::league::League;
    use serde_json::{Value, json};

    fn definition(kind: &str) -> CompetitionDefinition {
        serde_json::from_value(json!({
            "id":"authored", "name":"Authored", "type":"League", "scope":"Domestic",
            "countryId":"AR", "format":{"kind":kind,"legs":1},
            "participants":{"explicit":["a","b","c","d"]},
            "seasonStartMonth":2,"seasonStartDay":1,
            "calendar":{"division":{"familyId":"ar-league","tier":1,"phase":"opening"},
                        "windowEnd":{"month":6,"day":30}}
        }))
        .unwrap()
    }
    fn build(def: &CompetitionDefinition, season: u32) -> League {
        build_explicit_competition(
            def,
            season,
            Utc.with_ymd_and_hms(2033, 2, 1, 0, 0, 0).unwrap(),
        )
        .unwrap()
    }
    fn metadata() -> Value {
        json!({"definition_id":"authored","edition_basis":{"kind":"calendarYear"},
            "league_legs":1,"matchday_gap_days":7,
            "season":{"division":{"familyId":"ar-league","tier":1,"phase":"opening"},
                      "windowEnd":{"month":6,"day":30}}})
    }
    #[test]
    fn authored_league_calendar_retains_identity_and_single_leg_shape() {
        let competition = build(&definition("LeagueTable"), 2033);
        assert_eq!(competition.fixtures.len(), 6);
        let mut dates: Vec<_> = competition
            .fixtures
            .iter()
            .map(|fixture| fixture.date.as_str())
            .collect();
        dates.sort();
        assert_eq!(
            dates,
            vec![
                "2033-02-01",
                "2033-02-01",
                "2033-02-08",
                "2033-02-08",
                "2033-02-15",
                "2033-02-15"
            ]
        );
        assert_eq!(
            serde_json::to_value(&competition).unwrap()["calendar"],
            metadata()
        );
        assert_eq!(competition.season, 2033);
    }
    #[test]
    fn future_edition_identity_does_not_follow_the_clock() {
        let competition = build(&definition("LeagueTable"), 2038);
        assert_eq!(competition.season, 2038);
        assert_eq!(competition.fixtures[0].date, "2033-02-01");
        assert_eq!(
            serde_json::to_value(&competition).unwrap()["calendar"]["edition_basis"],
            json!({"kind":"calendarYear"})
        );
    }
    #[test]
    fn calendar_metadata_survives_core_serialization() {
        let mut raw =
            serde_json::to_value(League::new("authored".into(), "Authored".into(), 2033, &[]))
                .unwrap();
        raw["calendar"] = metadata();
        let league: League = serde_json::from_value(raw).unwrap();
        assert_eq!(
            serde_json::to_value(league).unwrap()["calendar"],
            metadata()
        );
    }
    #[test]
    fn missing_calendar_json_remains_backward_compatible() {
        let mut raw = serde_json::to_value(League::default()).unwrap();
        raw.as_object_mut().unwrap().remove("calendar");
        let league: League = serde_json::from_value(raw).unwrap();
        assert!(serde_json::to_value(league).unwrap()["calendar"].is_null());
        let mut raw = serde_json::to_value(definition("LeagueTable")).unwrap();
        raw.as_object_mut().unwrap().remove("calendar");
        let def: CompetitionDefinition = serde_json::from_value(raw).unwrap();
        assert!(def.calendar.is_none());
    }
    #[test]
    fn cup_calendar_keeps_its_opener_without_inventing_league_shape() {
        for kind in ["Knockout", "GroupAndKnockout"] {
            let mut raw = serde_json::to_value(definition(kind)).unwrap();
            raw["type"] = json!("Cup");
            raw["calendar"] = Value::Null;
            raw["seasonStartMonth"] = json!(3);
            raw["seasonStartDay"] = json!(8);
            let def = serde_json::from_value(raw).unwrap();
            let cup = build_explicit_competition(
                &def,
                2033,
                Utc.with_ymd_and_hms(2033, 3, 8, 0, 0, 0).unwrap(),
            )
            .unwrap();
            assert_eq!(
                cup.fixtures
                    .iter()
                    .map(|fixture| fixture.date.as_str())
                    .min(),
                Some("2033-03-08")
            );
            let saved = serde_json::to_value(&cup).unwrap();
            assert_eq!(saved["calendar"]["definition_id"], "authored");
            assert!(saved["calendar"]["league_legs"].is_null());
            assert!(saved["calendar"]["matchday_gap_days"].is_null());
            assert_eq!((cup.season_start_month, cup.season_start_day), (3, 8));
        }
    }
    #[test]
    fn leap_opener_keeps_authored_day_and_existing_clamp() {
        let mut def = definition("LeagueTable");
        def.season_start_day = Some(29);
        let start = crate::generator::next_season_start(
            Utc.with_ymd_and_hms(2033, 1, 1, 0, 0, 0).unwrap(),
            2,
            29,
        );
        let league = build_explicit_competition(&def, 2033, start).unwrap();
        assert_eq!(league.fixtures[0].date, "2033-02-28");
        assert_eq!(league.season_start_day, 29);
        assert_eq!(
            serde_json::to_value(league).unwrap()["calendar"]["definition_id"],
            "authored"
        );
    }
    #[test]
    fn invalid_calendar_definition_is_rejected_before_building() {
        for calendar in [
            json!({"division":{"familyId":"","tier":1,"phase":"opening"},"windowEnd":{"month":6,"day":30}}),
            json!({"division":{"familyId":"family","tier":0,"phase":"opening"},"windowEnd":{"month":6,"day":30}}),
            json!({"windowEnd":{"month":2,"day":30}}),
        ] {
            let mut raw = serde_json::to_value(definition("LeagueTable")).unwrap();
            raw["calendar"] = calendar;
            let def: CompetitionDefinition = serde_json::from_value(raw).unwrap();
            let file = crate::generator::CompetitionDefinitionFile {
                format_version: 1,
                competitions: vec![def],
            };
            let ctx = crate::generator::WorldValidationContext {
                team_ids: ["a", "b", "c", "d"].into(),
                country_codes: ["AR"].into(),
                region_ids: Default::default(),
            };
            let errors = crate::generator::validate_definitions(&file, &ctx);
            assert!(
                errors
                    .iter()
                    .any(|e| e.code == "be.error.competitionDef.invalidCalendar"
                        && e.competition_index == Some(0)),
                "{errors:?}"
            );
        }
    }
    /// Whether validating a file holding just `def` reports an invalid calendar.
    fn calendar_is_rejected(def: CompetitionDefinition) -> bool {
        let file = crate::generator::CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![def],
        };
        let ctx = crate::generator::WorldValidationContext {
            team_ids: ["a", "b", "c", "d"].into(),
            country_codes: ["AR"].into(),
            region_ids: Default::default(),
        };
        crate::generator::validate_definitions(&file, &ctx)
            .iter()
            .any(|error| error.code == "be.error.competitionDef.invalidCalendar")
    }

    /// Given the opening half of an Argentine split season: a domestic league table with a
    ///       family, tier 1, and a window ending on 30 June
    /// When its definition is validated
    /// Then its calendar is accepted
    #[test]
    fn a_valid_split_season_division_calendar_validates_cleanly() {
        assert!(!calendar_is_rejected(definition("LeagueTable")));
    }

    /// Given a domestic league table whose division plays one annual season, with no window end
    /// When its definition is validated
    /// Then its calendar is accepted: only a split season's half needs to say when it ends
    #[test]
    fn an_annual_division_without_a_window_end_validates_cleanly() {
        let mut raw = serde_json::to_value(definition("LeagueTable")).unwrap();
        raw["calendar"] = json!({"division":{"familyId":"ar-league","tier":1,"phase":"annual"}});
        assert!(!calendar_is_rejected(serde_json::from_value(raw).unwrap()));
    }

    /// Given a domestic knockout cup that claims a division calendar, with a valid window end
    /// When its definition is validated
    /// Then its calendar is rejected: only a league table can be a division of a pyramid
    #[test]
    fn a_division_calendar_on_a_knockout_competition_is_rejected() {
        let mut raw = serde_json::to_value(definition("Knockout")).unwrap();
        raw["type"] = json!("Cup");
        assert!(calendar_is_rejected(serde_json::from_value(raw).unwrap()));
    }

    /// Given a league table that claims a division calendar but is played at continental scope
    /// When its definition is validated
    /// Then its calendar is rejected: a division belongs to one country's domestic pyramid
    #[test]
    fn a_division_calendar_outside_domestic_scope_is_rejected() {
        let mut raw = serde_json::to_value(definition("LeagueTable")).unwrap();
        raw["scope"] = json!("Continental");
        assert!(calendar_is_rejected(serde_json::from_value(raw).unwrap()));
    }

    /// Given the opening half of a split season with no window end
    /// When its definition is validated
    /// Then its calendar is rejected: a half must say when it ends
    #[test]
    fn a_split_season_half_without_a_window_end_is_rejected() {
        let mut raw = serde_json::to_value(definition("LeagueTable")).unwrap();
        raw["calendar"] = json!({"division":{"familyId":"ar-league","tier":1,"phase":"opening"}});
        assert!(calendar_is_rejected(serde_json::from_value(raw).unwrap()));
    }

    #[test]
    fn selector_calendar_uses_the_same_metadata_rule() {
        let mut raw = serde_json::to_value(definition("LeagueTable")).unwrap();
        raw["participants"] = json!({"selector":{"kind":"allInCountry","country":"AR"}});
        let def = serde_json::from_value(raw).unwrap();
        let teams = ["a", "b", "c", "d"]
            .into_iter()
            .map(|id| {
                domain::team::Team::new(
                    id.into(),
                    id.into(),
                    id.into(),
                    "AR".into(),
                    "City".into(),
                    "Stadium".into(),
                    1000,
                )
            })
            .collect();
        let world = crate::generator::WorldData {
            teams,
            ..Default::default()
        };
        let file = crate::generator::CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![def],
        };
        let leagues = crate::generator::resolve_definitions(
            &file,
            &world,
            2033,
            Utc.with_ymd_and_hms(2033, 7, 1, 0, 0, 0).unwrap(),
        );
        assert_eq!(leagues.len(), 1);
        assert_eq!(
            serde_json::to_value(&leagues[0]).unwrap()["calendar"],
            metadata()
        );
    }

    #[test]
    fn regenerated_edition_keeps_calendar_identity_and_updates_label_basis() {
        let mut bases = Vec::new();
        let mut expected = Vec::new();
        for kind in ["LeagueTable", "Knockout", "GroupAndKnockout"] {
            for season in [6, 2031, u32::MAX] {
                let mut def = definition(kind);
                if kind != "LeagueTable" {
                    def.calendar = None;
                    def.r#type = domain::league::CompetitionType::Cup;
                }
                let start = Utc.with_ymd_and_hms(2030, 2, 1, 0, 0, 0).unwrap();
                let mut league = build_explicit_competition(&def, 5, start).unwrap();
                let before = serde_json::to_value(&league).unwrap()["calendar"].clone();
                assert_eq!(
                    before["edition_basis"],
                    json!({"kind":"legacyOrdinal","season_at_opener":5,"opener_year":2030})
                );
                let next = Utc.with_ymd_and_hms(2031, 2, 1, 0, 0, 0).unwrap();
                match kind {
                    "LeagueTable" => crate::schedule::regenerate_league_for_season(
                        &mut league,
                        season,
                        next.date_naive().into(),
                    ),
                    "Knockout" => crate::schedule::regenerate_knockout_for_season(
                        &mut league,
                        season,
                        next.into(),
                    ),
                    _ => crate::group_stage::regenerate_for_season(
                        &mut league,
                        season,
                        next.date_naive().into(),
                    ),
                }
                let after = serde_json::to_value(&league).unwrap()["calendar"].clone();
                assert_eq!(league.season, season);
                bases.push((kind, season, after["edition_basis"].clone()));
                expected.push((
                    kind,
                    season,
                    match season {
                        6 => {
                            json!({"kind":"legacyOrdinal","season_at_opener":6,"opener_year":2031})
                        }
                        2031 => json!({"kind":"calendarYear"}),
                        _ => json!({"kind":"unresolved"}),
                    },
                ));
                for key in [
                    "definition_id",
                    "league_legs",
                    "matchday_gap_days",
                    "season",
                ] {
                    assert_eq!(after[key], before[key], "{kind}: {key}");
                }
            }
        }
        assert_eq!(bases, expected);
    }

    #[test]
    fn unrepresentable_edition_label_does_not_invent_calendar_provenance() {
        for season in [0, u32::MAX] {
            let league = build(&definition("LeagueTable"), season);
            assert_eq!(league.season, season);
            assert_eq!(league.fixtures[0].date, "2033-02-01");
            assert_eq!(
                serde_json::to_value(league).unwrap()["calendar"]["edition_basis"],
                json!({"kind":"unresolved"})
            );
        }
    }
}
