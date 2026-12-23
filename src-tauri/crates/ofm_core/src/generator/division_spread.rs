//! How far apart a division's clubs are (#1524).
//!
//! A nation's clubs are given one spread of reputations whether they play in one division or in
//! several, so each of two divisions holds half of it, and its squads come out closer together than
//! a one-division nation's. The rule (maintainer, 23 Dec 2026): a division's spread does not depend
//! on how many divisions its nation has. A club's playing standard is therefore taken as far from
//! its division's average, for its place there, as its nation's clubs are from the nation's.
//!
//! Only the standard its players are drawn at moves. The club's reputation, and all that follows
//! from it (money, ground, cup places), stays what it was, and so does its division's average.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::competition_def::{
    CompetitionDefinitionFile, CompetitionField, ReputationBasis, resolve_definition_participants,
};
use super::generation::expected_moments;
use domain::league::{CompetitionFormat, CompetitionScope, CompetitionType};

/// Where a club plays: its nation, and the rank of its division there (the lower the higher up).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DivisionPlace {
    pub(super) nation: String,
    pub(super) rank: u32,
}

/// How the clubs of one division are spread around its average reputation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DivisionSpread {
    /// The division's average reputation.
    centre: f64,
    /// How many times further from the centre a club's standard is taken than its reputation is.
    /// Never below 1: a division already as spread as its nation is left alone.
    stretch: f64,
    /// The variance (reputation squared) the stretch adds between the division's clubs.
    added_variance: f64,
}

impl DivisionSpread {
    /// A club whose standard is its reputation's: its nation has one division, or it is in none.
    pub(super) const UNCHANGED: Self = Self {
        centre: 0.0,
        stretch: 1.0,
        added_variance: 0.0,
    };

    /// The spread of a division whose clubs draw their reputations from `clubs`, in a nation whose
    /// clubs draw theirs from `nation` over `divisions` levels.
    ///
    /// The stretch stops at the number of levels. That is what splitting one even spread takes
    /// away, and an author who writes two tight divisions far apart meant them tight: the gap
    /// between them must not be read as a spread each of them lacks.
    fn of_division(clubs: &[[u32; 2]], nation: &[[u32; 2]], divisions: usize) -> Self {
        let (centre, variance) = expected_moments(clubs.iter().copied());
        let (_, nation_variance) = expected_moments(nation.iter().copied());
        if divisions < 2 || variance <= 0.0 {
            return Self::UNCHANGED;
        }
        let stretch = (nation_variance / variance)
            .sqrt()
            .clamp(1.0, divisions as f64);
        Self {
            centre,
            stretch,
            added_variance: variance * (stretch.powi(2) - 1.0),
        }
    }

    /// The reputation whose standard a club of `reputation` plays at.
    pub(super) fn standard_reputation(&self, reputation: u32) -> f64 {
        let reputation = f64::from(reputation);
        // Not `centre + stretch * offset` for every club: an unchanged one keeps its exact figure.
        reputation + (self.stretch - 1.0) * (reputation - self.centre)
    }

    pub(super) fn added_variance(&self) -> f64 {
        self.added_variance
    }
}

/// The spread of each club's division, in the order of `places`: club `i` plays at `places[i]`
/// (`None` in no division) and draws its reputation from `ranges[i]`.
pub(super) fn division_spreads(
    places: &[Option<DivisionPlace>],
    ranges: &[[u32; 2]],
) -> Vec<DivisionSpread> {
    let mut by_division: BTreeMap<&DivisionPlace, Vec<[u32; 2]>> = BTreeMap::new();
    let mut by_nation: HashMap<&str, Vec<[u32; 2]>> = HashMap::new();
    let mut ranks: HashMap<&str, BTreeSet<u32>> = HashMap::new();
    for (place, range) in places.iter().zip(ranges) {
        let Some(place) = place else { continue };
        by_division.entry(place).or_default().push(*range);
        by_nation.entry(&place.nation).or_default().push(*range);
        ranks.entry(&place.nation).or_default().insert(place.rank);
    }
    let spreads: BTreeMap<&DivisionPlace, DivisionSpread> = by_division
        .iter()
        .map(|(place, clubs)| {
            let nation = place.nation.as_str();
            let spread =
                DivisionSpread::of_division(clubs, &by_nation[nation], ranks[nation].len());
            (*place, spread)
        })
        .collect();
    places
        .iter()
        .map(|place| {
            place
                .as_ref()
                .and_then(|place| spreads.get(place).copied())
                .unwrap_or(DivisionSpread::UNCHANGED)
        })
        .collect()
}

/// Where each club of `field` plays by the domestic league tables of `competitions`, in the order
/// of the field's clubs. The resolver is the one that builds the competitions, ranking by the
/// authored reputations as a package's career does. A club in two tables (a split season) is placed
/// in the higher one.
pub(super) fn places_in_competitions(
    competitions: &CompetitionDefinitionFile,
    field: &CompetitionField,
) -> Vec<Option<DivisionPlace>> {
    let entrants = resolve_definition_participants(competitions, field, ReputationBasis::Stored);
    let mut rank_of: HashMap<&str, u32> = HashMap::new();
    for league in competitions.competitions.iter().filter(|competition| {
        competition.r#type == CompetitionType::League
            && competition.scope == CompetitionScope::Domestic
            && competition.format.kind == CompetitionFormat::LeagueTable
    }) {
        for club in entrants.get(&league.id).into_iter().flatten() {
            rank_of
                .entry(club.as_str())
                .and_modify(|rank| *rank = (*rank).min(league.priority))
                .or_insert(league.priority);
        }
    }
    field
        .clubs
        .iter()
        .map(|club| {
            rank_of.get(club.id.as_str()).map(|&rank| DivisionPlace {
                nation: club.nation.clone(),
                rank,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(nation: &str, rank: u32) -> Option<DivisionPlace> {
        Some(DivisionPlace {
            nation: nation.to_string(),
            rank,
        })
    }

    /// `count` clubs whose pinned reputations fall evenly from `top` to `bottom`.
    fn evenly(top: u32, bottom: u32, count: u32) -> Vec<[u32; 2]> {
        (0..count)
            .map(|club| top - (top - bottom) * club / (count - 1))
            .map(|reputation| [reputation, reputation])
            .collect()
    }

    /// `ranges` split into divisions of `size` clubs, from the top.
    fn divisions_of(nation: &str, ranges: &[[u32; 2]], size: usize) -> Vec<Option<DivisionPlace>> {
        (0..ranges.len())
            .map(|club| place(nation, (club / size) as u32))
            .collect()
    }

    /// The mean and spread of the standards the clubs of `range` play at.
    fn standards(
        spreads: &[DivisionSpread],
        ranges: &[[u32; 2]],
        clubs: std::ops::Range<usize>,
    ) -> (f64, f64) {
        let standards: Vec<f64> = clubs
            .map(|club| spreads[club].standard_reputation(ranges[club][0]))
            .collect();
        let count = standards.len() as f64;
        let mean = standards.iter().sum::<f64>() / count;
        let variance = standards
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f64>()
            / count;
        (mean, variance.sqrt())
    }

    fn sd(ranges: &[[u32; 2]]) -> f64 {
        expected_moments(ranges.iter().copied()).1.sqrt()
    }

    /// Given a nation of one division and clubs in no division at all,
    /// When their spreads are read,
    /// Then every club plays at exactly its reputation, and nothing is added.
    #[test]
    fn a_one_division_nation_does_not_move() {
        let ranges = evenly(740, 320, 20);
        let mut places = divisions_of("PT", &ranges, 20);
        places[19] = None;

        let spreads = division_spreads(&places, &ranges);

        assert!(
            spreads
                .iter()
                .all(|spread| *spread == DivisionSpread::UNCHANGED)
        );
        assert_eq!(spreads[3].standard_reputation(701), 701.0);
    }

    /// Given a nation whose reputations fall evenly over two divisions, and over three,
    /// When each division's standards are read,
    /// Then each is as spread as the whole nation, within 5%, around its own unmoved average: the
    ///      number of divisions makes no difference.
    #[test]
    fn a_divisions_spread_does_not_depend_on_how_many_divisions_its_nation_has() {
        for divisions in [2usize, 3] {
            let ranges = evenly(850, 430, 20 * divisions as u32);
            let spreads = division_spreads(&divisions_of("ENG", &ranges, 20), &ranges);

            for division in 0..divisions {
                let clubs = division * 20..(division + 1) * 20;
                let (mean, spread) = standards(&spreads, &ranges, clubs.clone());
                let average = expected_moments(ranges[clubs].iter().copied()).0;
                assert!(
                    (spread / sd(&ranges) - 1.0).abs() < 0.05,
                    "{divisions} divisions, number {division}: {spread:.1} against {:.1}",
                    sd(&ranges)
                );
                assert!((mean - average).abs() < 1e-6, "{mean} against {average}");
            }
        }
    }

    /// Given a package's two tight divisions written far apart: 850 to 900, and 300 to 350,
    /// When the top division's spread is read,
    /// Then it is doubled and no more: the gap between the divisions is not spread they lack.
    #[test]
    fn two_tight_divisions_far_apart_are_stretched_no_more_than_twice() {
        let mut ranges = evenly(900, 850, 20);
        ranges.extend(evenly(350, 300, 20));

        let spreads = division_spreads(&divisions_of("ENG", &ranges, 20), &ranges);

        let (_, spread) = standards(&spreads, &ranges, 0..20);
        assert!(
            (spread / sd(&ranges[..20]) - 2.0).abs() < 1e-9,
            "{spread:.1} from {:.1}",
            sd(&ranges[..20])
        );
    }

    /// Given a nation whose second division holds clubs of every standing, as spread as the nation,
    /// When its spread is read,
    /// Then its clubs keep their standards: nothing is ever squeezed.
    #[test]
    fn a_division_as_spread_as_its_nation_is_left_alone() {
        let mut ranges = evenly(620, 580, 20);
        ranges.extend(evenly(850, 350, 20));

        let spreads = division_spreads(&divisions_of("ENG", &ranges, 20), &ranges);

        assert_eq!(spreads[20].standard_reputation(850), 850.0);
        assert_eq!(spreads[20].added_variance(), 0.0);
    }

    /// Given a two-division nation,
    /// When its division's spread is read,
    /// Then the variance it says it adds is the variance its clubs' standards gained.
    #[test]
    fn the_added_variance_is_what_the_standards_gained() {
        let ranges = evenly(850, 430, 40);
        let spreads = division_spreads(&divisions_of("ENG", &ranges, 20), &ranges);

        let (_, spread) = standards(&spreads, &ranges, 0..20);
        let gained = spread.powi(2) - sd(&ranges[..20]).powi(2);

        assert!(gained > 0.0);
        assert!((spreads[0].added_variance() - gained).abs() < 1e-6);
    }

    /// Given two nations, one of two divisions and one of one,
    /// When their spreads are read together,
    /// Then the second is left alone: a nation is measured on its own clubs.
    #[test]
    fn a_neighbours_divisions_do_not_widen_a_nation() {
        let mut ranges = evenly(850, 430, 40);
        let mut places = divisions_of("ENG", &ranges, 20);
        let portugal = evenly(740, 320, 20);
        places.extend(divisions_of("PT", &portugal, 20));
        ranges.extend(portugal);

        let spreads = division_spreads(&places, &ranges);

        assert!(spreads[0].added_variance() > 0.0);
        assert_eq!(spreads[40], DivisionSpread::UNCHANGED);
    }

    /// Given a package whose top division is a split season (two tables over the same clubs), whose
    ///       second takes the next clubs by reputation, and which also has a cup,
    /// When its clubs are placed,
    /// Then each is in its division, the top clubs in one only, and a club the cup alone names is in
    ///      none.
    #[test]
    fn a_packages_clubs_are_placed_by_its_league_tables() {
        let league = |id: &str, priority: u32, participants: serde_json::Value| {
            serde_json::json!({
                "id": id, "name": id, "type": "League", "scope": "Domestic", "priority": priority,
                "format": { "kind": "LeagueTable", "legs": 1 }, "participants": participants,
            })
        };
        let top = serde_json::json!({ "explicit": ["club-0", "club-1"] });
        let mut cup = league(
            "cup",
            0,
            serde_json::json!({ "explicit": ["club-0", "club-4"] }),
        );
        cup["type"] = "Cup".into();
        cup["format"] = serde_json::json!({ "kind": "Knockout" });
        let file: CompetitionDefinitionFile = serde_json::from_value(serde_json::json!({
            "competitions": [
                cup,
                league("closing", 2, top.clone()),
                league("opening", 1, top),
                league("second", 3, serde_json::json!({ "selector": {
                    "kind": "topByReputation", "country": "AR", "count": 2,
                    "excludeCompetitions": ["opening"],
                }})),
            ]
        }))
        .expect("the competitions deserialize");
        let clubs = (0..5)
            .map(|index| super::super::competition_def::FieldClub {
                id: format!("club-{index}"),
                nation: "AR".to_string(),
                reputation: 900 - index * 100,
                anonymous: false,
            })
            .collect();

        let places = places_in_competitions(&file, &CompetitionField::new(clubs, Vec::new()));

        assert_eq!(
            places,
            [
                place("AR", 1),
                place("AR", 1),
                place("AR", 3),
                place("AR", 3),
                None
            ]
        );
    }
}
