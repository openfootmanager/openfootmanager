//! A league table has to finish before its next season starts (#1895).

use domain::league::CompetitionFormat;

use super::{CompetitionDefinition, DefinitionError};
use crate::generator::FALLBACK_LEAGUE_ID;
use crate::schedule::{LEAGUE_MATCHDAY_GAP_DAYS, round_robin_matchdays};

const TOO_MANY_LEGS: &str = "be.error.package.tooManyLeagueLegs";
const TOO_MANY_CLUBS: &str = "be.error.package.tooManyLeagueClubs";

/// The most rounds that end before the league's start date comes round again.
const MAX_ROUNDS: usize = 364 / LEAGUE_MATCHDAY_GAP_DAYS as usize + 1;

/// `clubs` is the number that really play: an explicit list's length, or what a selector resolves to.
pub(super) fn validate(
    competition: &CompetitionDefinition,
    clubs: usize,
    errors: &mut Vec<DefinitionError>,
) {
    // The fallback league takes every club of the package whatever their number. Its author wrote no
    // league to correct, and a package without competitions has to stay playable.
    if competition.format.kind != CompetitionFormat::LeagueTable
        || competition.id == FALLBACK_LEAGUE_ID
    {
        return;
    }
    let legs = usize::from(competition.format.league_table_legs());
    let rounds_per_leg = round_robin_matchdays(clubs, 1);
    if rounds_per_leg * legs <= MAX_ROUNDS {
        return;
    }
    let error = |code| {
        DefinitionError::new(code, &competition.id)
            .with("name", competition.name.as_str())
            .with("clubs", clubs.to_string())
    };
    let max_legs = MAX_ROUNDS / rounds_per_leg;
    errors.push(if max_legs == 0 {
        // An even field of n clubs plays n - 1 rounds a leg.
        error(TOO_MANY_CLUBS).with("maxClubs", (MAX_ROUNDS + 1).to_string())
    } else {
        error(TOO_MANY_LEGS)
            .with("legs", legs.to_string())
            .with("maxLegs", max_legs.to_string())
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{
        DefinitionSources, PackageError, TeamDef, WorldPackage, build_world_from_package,
        validate_package,
    };
    use crate::schedule::build_round_robin_fixtures_with;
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

    /// Given twenty clubs in a knockout with three legs written
    /// When the package is checked
    /// Then nothing is said: only a league table plays a round robin of that length.
    #[test]
    fn a_knockout_has_no_league_length() {
        let found = listed(20, json!({"kind": "Knockout", "legs": 3}));

        assert!(found.is_empty(), "{found:?}");
    }

    /// Given a package of twenty-eight clubs and no competition, which the game puts in one league
    /// When a world is built from it
    /// Then it builds: a league the author did not write is not refused.
    #[test]
    fn a_package_without_competitions_still_builds_however_many_clubs_it_has() {
        let sources = DefinitionSources::embedded_only();

        let world = build_world_from_package(&package_of(28), Some(2031), &sources)
            .expect("the package builds");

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
