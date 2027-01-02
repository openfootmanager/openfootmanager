use domain::competition_calendar::{CalendarDate, SeasonCalendar};
use domain::team::Team;
use ofm_core::generator::{
    CompetitionDefinitionFile, WorldData, resolve_definitions, validate_definitions_for_world,
};
use serde_json::json;

fn world() -> WorldData {
    let teams = ["alb", "bor"].map(|id| {
        Team::new(
            id.into(),
            id.into(),
            id.into(),
            "ENG".into(),
            "City".into(),
            "Ground".into(),
            10_000,
        )
    });
    WorldData {
        teams: teams.into(),
        ..Default::default()
    }
}

fn season(month: u8, day: u8) -> CompetitionDefinitionFile {
    serde_json::from_value(json!({"competitions":[{
        "id":"league", "name":"League", "type":"League", "scope":"Domestic", "countryId":"ENG",
        "format":{"kind":"LeagueTable"}, "participants":{"explicit":["alb","bor"]},
        "seasonStartMonth":month, "seasonStartDay":day
    }]}))
    .unwrap()
}

/// Given numeric season fields, when checked and scheduled, then validation allows
/// leap day in any season and scheduling clamps the day to the target month's end.
#[test]
fn competition_openers_are_checked_against_a_leap_year_and_played_in_the_actual_year() {
    let world = world();
    for (year, month, day, problem, first) in [
        (2024, 2, 29, None, "2024-02-29"),
        (2025, 2, 29, None, "2025-02-28"),
        (
            2025,
            2,
            30,
            Some("be.error.competitionDef.invalidSeasonDay"),
            "2025-02-28",
        ),
        (
            2025,
            4,
            31,
            Some("be.error.competitionDef.invalidSeasonDay"),
            "2025-04-30",
        ),
        (
            2025,
            13,
            1,
            Some("be.error.competitionDef.invalidSeasonMonth"),
            "2025-12-01",
        ),
        (
            2025,
            0,
            1,
            Some("be.error.competitionDef.invalidSeasonMonth"),
            "2025-01-01",
        ),
        (
            2025,
            7,
            0,
            Some("be.error.competitionDef.invalidSeasonDay"),
            "2025-07-01",
        ),
    ] {
        let file = season(month, day);
        let errors = validate_definitions_for_world(&file, &world);
        assert_eq!(
            errors.iter().map(|e| e.code.as_str()).collect::<Vec<_>>(),
            problem.as_slice(),
            "{month}/{day}"
        );
        let anchor = format!("{year}-01-01T00:00:00Z").parse().unwrap();
        let leagues = resolve_definitions(&file, &world, year, anchor);
        assert_eq!(leagues[0].fixtures[0].date, first);
    }
}

/// Given a competition with a window end, when validated and built, then the end
/// is checked as a month and day and carried unchanged to the edition's calendar.
#[test]
fn a_season_window_can_end_on_leap_day_but_not_on_an_impossible_date() {
    let world = world();
    for (month, day, valid) in [
        (2, 29, true),
        (2, 30, false),
        (4, 31, false),
        (13, 1, false),
        (1, 0, false),
    ] {
        let mut file = season(8, 1);
        let end = CalendarDate { month, day };
        file.competitions[0].calendar = Some(SeasonCalendar {
            division: None,
            window_end: Some(end),
        });
        let errors = validate_definitions_for_world(&file, &world);
        if valid {
            assert!(errors.is_empty(), "{errors:?}");
        } else {
            assert_eq!(errors.len(), 1);
            assert_eq!(errors[0].code, "be.error.competitionDef.invalidCalendar");
        }
        let leagues =
            resolve_definitions(&file, &world, 2025, "2025-07-01T00:00:00Z".parse().unwrap());
        assert_eq!(
            leagues[0].calendar.as_ref().unwrap().season.window_end,
            Some(end)
        );
    }
}

/// Given the exact opener or a second later, when finding the next edition,
/// then equality keeps this edition and a later instant uses the clamped next year.
#[test]
fn the_next_season_start_includes_the_instant_it_is_asked_about() {
    for (after, expected) in [
        ("2024-02-29T00:00:00Z", "2024-02-29T00:00:00Z"),
        ("2024-02-29T00:00:01Z", "2025-02-28T00:00:00Z"),
    ] {
        let next = ofm_core::generator::next_season_start(after.parse().unwrap(), 2, 29);
        assert_eq!(serde_json::to_value(next).unwrap(), expected);
    }
}
