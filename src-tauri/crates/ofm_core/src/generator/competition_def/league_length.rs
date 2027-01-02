//! A league table has to finish before its next season starts (#1895).

use domain::league::CompetitionFormat;

use super::{CompetitionDefinition, DefinitionError, clamped_season_day};
use crate::schedule::{matchday_gap, round_robin_matchdays};

const TOO_MANY_LEGS: &str = "be.error.package.tooManyLeagueLegs";
const TOO_MANY_CLUBS: &str = "be.error.package.tooManyLeagueClubs";

/// The last day a league can play on, counted from its first: the one before a year has passed.
const LAST_DAY: u32 = 364;

/// Any year: a World Cup summer changes the days between rounds, never whether they fit. A window
/// that leaves room for more than the shortest gap ends within the year whatever gap it gets.
const SAMPLE_YEAR: i32 = 2033;

/// The most rounds of `legs` legs that end before the league's start date comes round again, at the
/// days between rounds its schedule is drawn with.
fn max_rounds(competition: &CompetitionDefinition, clubs: usize, legs: u8) -> usize {
    let start = clamped_season_day(
        SAMPLE_YEAR,
        competition.season_start_month.unwrap_or(8),
        competition.season_start_day.unwrap_or(1),
    );
    let country = competition.country_id.as_deref();
    let season = competition.calendar.clone().unwrap_or_default();
    (LAST_DAY / matchday_gap(country, legs, &season, clubs, start)) as usize + 1
}

/// `clubs` is the number that really play: an explicit list's length, or what a selector resolves to.
pub(super) fn validate(
    competition: &CompetitionDefinition,
    clubs: usize,
    errors: &mut Vec<DefinitionError>,
) {
    if competition.format.kind != CompetitionFormat::LeagueTable {
        return;
    }
    let legs = competition.format.league_table_legs();
    let rounds_per_leg = round_robin_matchdays(clubs, 1);
    let rounds = max_rounds(competition, clubs, legs);
    if rounds_per_leg * usize::from(legs) <= rounds {
        return;
    }
    let error = |code| {
        DefinitionError::new(code, &competition.id)
            .with("name", competition.name.as_str())
            .with("clubs", clubs.to_string())
    };
    // One leg can have less time between its rounds than several do.
    let rounds_of_one_leg = max_rounds(competition, clubs, 1);
    errors.push(if rounds_per_leg > rounds_of_one_leg {
        // An even field of n clubs plays n - 1 rounds a leg, and an odd one n.
        let max_clubs = rounds_of_one_leg.div_ceil(2) * 2;
        error(TOO_MANY_CLUBS).with("maxClubs", max_clubs.to_string())
    } else {
        error(TOO_MANY_LEGS)
            .with("legs", legs.to_string())
            .with("maxLegs", (rounds / rounds_per_leg).max(1).to_string())
    });
}

/// Whether `error` says a league cannot end within a year.
pub(in crate::generator) fn is_too_long(error: &DefinitionError) -> bool {
    [TOO_MANY_LEGS, TOO_MANY_CLUBS].contains(&error.code.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{
        DefinitionSources, PackageError, TeamDef, WorldMetaDef, WorldPackage,
        build_explicit_competition, build_world_from_package, export_world_to_json,
        load_world_from_json, merge_world_packages, validate_package,
    };
    use crate::schedule::{LEAGUE_MATCHDAY_GAP_DAYS, build_round_robin_fixtures_with};
    use domain::date::Day;
    use domain::league::FixtureCompetition;
    use serde_json::json;

    fn club_ids(clubs: usize) -> Vec<String> {
        (0..clubs).map(|number| format!("club-{number}")).collect()
    }

    fn package_of(clubs: usize) -> WorldPackage {
        let mut package = WorldPackage::default();
        package.teams.extend(club_ids(clubs).iter().map(|id| {
            serde_json::from_value::<TeamDef>(json!({
                "id": id, "name": id, "city": "City", "country": "ENG",
                "colors": {"primary": "#000000", "secondary": "#ffffff"}
            }))
            .expect("a club")
        }));
        package
    }

    /// What `ofm-cli validate` and the World Editor both report for a package of `clubs` clubs and
    /// one competition.
    fn problems(
        clubs: usize,
        format: serde_json::Value,
        participants: serde_json::Value,
    ) -> Vec<PackageError> {
        let mut package = package_of(clubs);
        package.competitions.push(
            serde_json::from_value(json!({
                "id": "league-a", "name": "League A", "type": "League", "scope": "Domestic",
                "format": format, "participants": participants
            }))
            .expect("a competition"),
        );
        validate_package(&package)
    }

    fn listed(clubs: usize, format: serde_json::Value) -> Vec<PackageError> {
        problems(clubs, format, json!({"explicit": club_ids(clubs)}))
    }

    /// The opening half of a split season in Argentina, over `legs` legs.
    fn opening_half(clubs: usize, legs: u8) -> CompetitionDefinition {
        serde_json::from_value(json!({
            "id": "league-a", "name": "League A", "type": "League", "scope": "Domestic",
            "countryId": "AR", "format": {"kind": "LeagueTable", "legs": legs},
            "participants": {"explicit": club_ids(clubs)},
            "seasonStartMonth": 2, "seasonStartDay": 1,
            "calendar": {
                "division": {"familyId": "league", "tier": 1, "phase": "opening"},
                "windowEnd": {"month": 7, "day": 31}
            }
        }))
        .expect("a competition")
    }

    fn opening_half_problems(clubs: usize, legs: u8) -> Vec<PackageError> {
        let mut package = package_of(clubs);
        package.competitions.push(opening_half(clubs, legs));
        validate_package(&package)
    }

    fn param<'a>(error: &'a PackageError, key: &str) -> Option<&'a str> {
        let mut params = error.params.iter();
        params
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// Given four clubs who play each other three times
    /// When the package is checked
    /// Then nothing is wrong: nine rounds fit in a year.
    #[test]
    fn four_clubs_may_play_three_legs() {
        let found = listed(4, json!({"kind": "LeagueTable", "legs": 3}));

        assert!(found.is_empty(), "{found:?}");
    }

    /// Given twenty listed clubs who play each other three times, 57 rounds at one a week
    /// When the package is checked
    /// Then the league is refused by name, with the two legs it can have.
    #[test]
    fn a_league_longer_than_a_year_is_refused_with_the_legs_it_can_have() {
        let found = listed(20, json!({"kind": "LeagueTable", "legs": 3}));

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_LEGS);
        for (key, value) in [
            ("name", "League A"),
            ("competition", "league-a"),
            ("clubs", "20"),
            ("legs", "3"),
            ("maxLegs", "2"),
        ] {
            assert_eq!(param(&found[0], key), Some(value), "{key}");
        }
    }

    /// Given a selector asking for up to a hundred clubs, with twenty in the package and then four
    /// When each league of three legs is checked
    /// Then only the twenty are refused: the clubs that play decide, not the number asked for.
    #[test]
    fn a_selector_is_judged_by_the_clubs_it_finds() {
        let check = |clubs| {
            problems(
                clubs,
                json!({"kind": "LeagueTable", "legs": 3}),
                json!({"selector": {"kind": "topByReputation", "country": "ENG", "count": 100}}),
            )
        };

        let found = check(20);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(param(&found[0], "maxLegs"), Some("2"));
        let found = check(4);
        assert!(found.is_empty(), "{found:?}");
    }

    /// A patch of twenty-eight clubs with one league of two legs, which takes them from
    /// `participants`: one leg too many.
    fn patch_with_a_long_league(participants: serde_json::Value) -> WorldPackage {
        let mut patch = package_of(28);
        patch.meta = Some(WorldMetaDef {
            id: "package-a".into(),
            name: "Package A".into(),
            version: "1.0.0".into(),
            license: "CC0-1.0".into(),
            package_type: "patch".into(),
            ..WorldMetaDef::default()
        });
        patch.competitions.push(
            serde_json::from_value(json!({
                "id": "league-a", "name": "League A", "type": "League", "scope": "Domestic",
                "format": {"kind": "LeagueTable"}, "participants": participants
            }))
            .expect("a competition"),
        );
        patch
    }

    /// Given a patch whose league takes every club of a country, with one club too many of its own
    /// When the patch is checked by itself and then as the whole world
    /// Then only the world is refused: until then a base could change which clubs the league finds.
    #[test]
    fn a_patch_selector_is_judged_in_the_merged_world() {
        let patch = || {
            patch_with_a_long_league(
                json!({"selector": {"kind": "allInCountry", "country": "ENG"}}),
            )
        };

        let found = validate_package(&patch());
        assert!(found.is_empty(), "{found:?}");
        let (_, found) = merge_world_packages(vec![patch()]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_LEGS);
    }

    /// Given a patch whose league lists its clubs
    /// When the patch is checked by itself
    /// Then the length is refused at once: no base changes a written list.
    #[test]
    fn a_patch_list_is_judged_by_itself() {
        let patch = patch_with_a_long_league(json!({"explicit": club_ids(28)}));

        let found = validate_package(&patch);

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_LEGS);
    }

    /// Given twenty-eight clubs and no legs written, so two: 54 rounds
    /// When the package is checked
    /// Then the league is refused, with the one leg it can have.
    #[test]
    fn the_default_of_two_legs_is_checked_too() {
        let found = listed(28, json!({"kind": "LeagueTable"}));

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(param(&found[0], "legs"), Some("2"));
        assert_eq!(param(&found[0], "maxLegs"), Some("1"));
    }

    /// Given the largest field that fits with one leg, and one of a club more
    /// When each is checked
    /// Then the larger is refused for its clubs, since no number of legs would do.
    #[test]
    fn a_field_too_large_for_one_leg_is_told_how_many_clubs_fit() {
        let one_leg = || json!({"kind": "LeagueTable", "legs": 1});

        let found = listed(54, one_leg());
        assert!(found.is_empty(), "{found:?}");
        let found = listed(55, one_leg());
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_CLUBS);
        assert_eq!(param(&found[0], "maxClubs"), Some("54"));
    }

    /// Given an opening half of fifty-six clubs, in a year with a World Cup and in one without
    /// When the game draws its fixtures
    /// Then they end before the next season in both years, and the package is accepted.
    #[test]
    fn an_opening_half_is_judged_by_the_days_between_its_rounds() {
        for year in [2033, 2034] {
            let start = Day::from_ymd(year, 2, 1).expect("a date").midnight();
            let half = build_explicit_competition(&opening_half(56, 1), year as u32, start)
                .expect("a league");
            let last = half.fixtures.iter().map(|fixture| &fixture.date).max();
            let next_season = Day::from_ymd(year + 1, 2, 1).expect("a date").to_iso();
            assert!(last.expect("fixtures") < &next_season, "{year}");
        }

        let found = opening_half_problems(56, 1);
        assert!(found.is_empty(), "{found:?}");
    }

    /// Given an opening half of fifty-six clubs who play each other twice
    /// When the package is checked
    /// Then it is told one leg fits, though a half of two legs plays only once a week.
    #[test]
    fn an_opening_half_of_two_legs_is_told_that_one_would_fit() {
        let found = opening_half_problems(56, 2);

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_LEGS);
        assert_eq!(param(&found[0], "maxLegs"), Some("1"));
    }

    /// Given the largest opening half that ends within a year, and one of a club more
    /// When each package is checked
    /// Then only the larger is refused, with the number of clubs that fits.
    #[test]
    fn an_opening_half_has_its_own_limit_of_clubs() {
        let found = opening_half_problems(122, 1);
        assert!(found.is_empty(), "{found:?}");

        let found = opening_half_problems(123, 1);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_CLUBS);
        assert_eq!(param(&found[0], "maxClubs"), Some("122"));
    }

    /// Given twenty clubs in a knockout with three legs written
    /// When the package is checked
    /// Then nothing is said: only a league table plays a round robin of that length.
    #[test]
    fn a_knockout_has_no_league_length() {
        let found = listed(20, json!({"kind": "Knockout", "legs": 3}));

        assert!(found.is_empty(), "{found:?}");
    }

    /// Given an authored league with the id the game gives the one it makes up, and 255 legs
    /// When the package is checked
    /// Then it is refused as under any other id.
    #[test]
    fn no_id_excuses_a_league_from_its_length() {
        let mut package = package_of(4);
        package.competitions.push(
            serde_json::from_value(json!({
                "id": "ofm-fallback-league", "name": "League A", "type": "League",
                "scope": "Domestic", "format": {"kind": "LeagueTable", "legs": 255},
                "participants": {"explicit": club_ids(4)}
            }))
            .expect("a competition"),
        );

        let found = validate_package(&package);

        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, TOO_MANY_LEGS);
    }

    /// Given a listed league too long for a year, beside a cup of seven clubs in groups of five
    /// When four clubs of each group go on, or two
    /// Then four are more than the smaller group has: the check names both problems, and a world that
    ///      carries them is refused. With two only the league is named, and the world loads.
    #[test]
    fn a_league_that_is_too_long_hides_no_other_problem() {
        let found_and_loads = |qualifiers: u8| {
            let mut package = package_of(28);
            for competition in [
                json!({
                    "id": "league-a", "name": "League A", "type": "League", "scope": "Domestic",
                    "format": {"kind": "LeagueTable"}, "participants": {"explicit": club_ids(28)}
                }),
                json!({
                    "id": "cup-a", "name": "Cup A", "type": "Cup", "scope": "Domestic",
                    "format": {
                        "kind": "GroupAndKnockout", "groupSize": 5, "qualifiersPerGroup": qualifiers
                    },
                    "participants": {
                        "selector": {"kind": "topByReputation", "country": "ENG", "count": 7}
                    }
                }),
            ] {
                package
                    .competitions
                    .push(serde_json::from_value(competition).expect("a competition"));
            }
            let mut world = build_world_from_package(
                &package_of(28),
                Some(2031),
                &DefinitionSources::embedded_only(),
            )
            .expect("the clubs make a world");
            let definitions = world.competition_definitions.as_mut();
            definitions.expect("a made-up league").competitions = package.competitions.clone();
            let exported = export_world_to_json(&world).expect("the world exports");
            let codes: Vec<String> = validate_package(&package)
                .into_iter()
                .map(|error| error.code)
                .collect();
            (codes, load_world_from_json(&exported).is_ok())
        };

        let impossible_cup = "be.error.competitionDef.invalidGroupQualification";
        assert_eq!(
            found_and_loads(4),
            (vec![TOO_MANY_LEGS.into(), impossible_cup.into()], false)
        );
        assert_eq!(found_and_loads(2), (vec![TOO_MANY_LEGS.into()], true));
    }

    /// Given a package of twenty-eight clubs and no competition, which the game puts in one league
    /// When a world is built from it, exported and loaded again
    /// Then both work: a league the author did not write is not refused.
    #[test]
    fn a_package_without_competitions_still_builds_however_many_clubs_it_has() {
        let sources = DefinitionSources::embedded_only();

        let world = build_world_from_package(&package_of(28), Some(2031), &sources)
            .expect("the package builds");

        let exported = export_world_to_json(&world).expect("the world exports");
        let world = load_world_from_json(&exported).expect("the exported world loads");
        let leagues = world.competition_definitions.expect("a made-up league");
        let clubs = leagues.competitions[0].participants.explicit.as_ref();
        assert_eq!(clubs.map(Vec::len), Some(28));
    }

    /// Given four clubs with the most legs the check allows, and with one more
    /// When the fixtures of each are made
    /// Then the allowed league ends before its start date comes round and the other does not.
    #[test]
    fn the_limit_matches_the_schedule_the_game_makes() {
        let start = Day::from_ymd(2026, 8, 1).expect("a date");
        let next_season = Day::from_ymd(2027, 8, 1).expect("a date").to_iso();
        let last_round = |legs| {
            let fixtures = build_round_robin_fixtures_with(
                "league-a",
                &club_ids(4),
                start,
                FixtureCompetition::League,
                legs,
                LEAGUE_MATCHDAY_GAP_DAYS.into(),
            );
            fixtures.into_iter().map(|fixture| fixture.date).max()
        };

        assert!(listed(4, json!({"kind": "LeagueTable", "legs": 17})).is_empty());
        assert!(last_round(17).expect("fixtures") < next_season);
        assert!(!listed(4, json!({"kind": "LeagueTable", "legs": 18})).is_empty());
        assert!(last_round(18).expect("fixtures") >= next_season);
    }
}
