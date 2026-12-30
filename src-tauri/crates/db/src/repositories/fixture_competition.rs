//! How a `FixtureCompetition` is stored as text, shared by every table that holds one.
//!
//! `fixtures` and the match-stats tables used to carry their own copies of this mapping, and they
//! drifted: the `fixtures` one only knew League, Friendly and PreseasonTournament, so every cup,
//! continental and international fixture saved correctly and loaded back as a league fixture.

use crate::stored_enum::{StoredEnum, stored_enum};
use domain::league::FixtureCompetition;

stored_enum!(FixtureCompetition {
    League => "League",
    Cup => "Cup",
    ContinentalClub => "ContinentalClub",
    InternationalClub => "InternationalClub",
    InternationalNation => "InternationalNation",
    Friendly => "Friendly",
    FriendlyCup => "FriendlyCup",
    PreseasonTournament => "PreseasonTournament",
});

pub(crate) fn fixture_competition_to_string(competition: &FixtureCompetition) -> String {
    competition.stored().to_string()
}

/// A name no variant has loads as a league fixture, so a save from a newer build still opens.
pub(crate) fn parse_fixture_competition(value: &str) -> FixtureCompetition {
    FixtureCompetition::from_stored(value).unwrap_or(FixtureCompetition::League)
}

/// Every kind of fixture, once. The shared list generates an exhaustive match, so a new
/// variant requires a stored name and a save/load test.
#[cfg(test)]
pub(crate) fn every_fixture_competition() -> [(&'static str, FixtureCompetition); 8] {
    use FixtureCompetition::*;
    crate::stored_text::stored_text_cases!(League; [
        ("League", League),
        ("Cup", Cup),
        ("ContinentalClub", ContinentalClub),
        ("InternationalClub", InternationalClub),
        ("InternationalNation", InternationalNation),
        ("Friendly", Friendly),
        ("FriendlyCup", FriendlyCup),
        ("PreseasonTournament", PreseasonTournament),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a stored name no variant has (a newer save's, or damaged)
    /// When it is read
    /// Then it loads as the default this repository names, so the save still opens.
    #[test]
    fn a_fixture_competition_no_variant_names_loads_as_a_league_fixture() {
        assert_eq!(
            parse_fixture_competition("NoSuchCompetition"),
            FixtureCompetition::League
        );
    }

    #[test]
    fn fixture_competitions_are_stored_by_name() {
        crate::stored_text::assert_stored_as(
            &every_fixture_competition(),
            fixture_competition_to_string,
            parse_fixture_competition,
        );
    }
}
