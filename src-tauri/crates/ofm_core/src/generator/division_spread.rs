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

/// Where a club plays: a league table, in the pyramid of one country.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct DivisionPlace {
    /// The country whose league it plays in, which need not be the club's own.
    pub(super) pyramid: String,
    /// How far down that pyramid, the lower the higher up. Parallel regional groups share a level.
    pub(super) level: u32,
    /// The table itself, among its pyramid's.
    pub(super) table: usize,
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
    /// A club whose standard is its reputation's: its pyramid has one level, or it is in no league.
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
    let mut by_pyramid: HashMap<&str, Vec<[u32; 2]>> = HashMap::new();
    let mut levels: HashMap<&str, BTreeSet<u32>> = HashMap::new();
    for (place, range) in places.iter().zip(ranges) {
        let Some(place) = place else { continue };
        by_division.entry(place).or_default().push(*range);
        by_pyramid.entry(&place.pyramid).or_default().push(*range);
        levels
            .entry(&place.pyramid)
            .or_default()
            .insert(place.level);
    }
    let spreads: BTreeMap<&DivisionPlace, DivisionSpread> = by_division
        .iter()
        .map(|(place, clubs)| {
            let pyramid = place.pyramid.as_str();
            let spread =
                DivisionSpread::of_division(clubs, &by_pyramid[pyramid], levels[pyramid].len());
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
/// in the higher one, and a league too small to be built is not there.
pub(super) fn places_in_competitions(
    competitions: &CompetitionDefinitionFile,
    field: &CompetitionField,
) -> Vec<Option<DivisionPlace>> {
    let entrants = resolve_definition_participants(competitions, field, ReputationBasis::Stored);
    let nation_of: HashMap<&str, &str> = field
        .clubs
        .iter()
        .map(|club| (club.id.as_str(), club.nation.as_str()))
        .collect();
    let mut tables: Vec<_> = competitions
        .competitions
        .iter()
        .enumerate()
        .filter(|(_, competition)| competition.is_ladder_table())
        .collect();
    tables.sort_by_key(|(_, league)| league.priority);
    let mut place_of: HashMap<&str, DivisionPlace> = HashMap::new();
    for (table, league) in tables {
        let Some(clubs) = entrants.get(&league.id).filter(|clubs| clubs.len() >= 2) else {
            continue;
        };
        // A league that names no country is its clubs' country's.
        let own_country = league.country_id.as_deref();
        let Some(pyramid) = own_country.or_else(|| {
            clubs
                .iter()
                .find_map(|club| nation_of.get(club.as_str()).copied())
        }) else {
            continue;
        };
        for club in clubs {
            place_of
                .entry(club.as_str())
                .or_insert_with(|| DivisionPlace {
                    pyramid: pyramid.to_string(),
                    level: league.priority,
                    table,
                });
        }
    }
    field
        .clubs
        .iter()
        .map(|club| place_of.get(club.id.as_str()).cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(pyramid: &str, level: u32, table: usize) -> Option<DivisionPlace> {
        Some(DivisionPlace {
            pyramid: pyramid.to_string(),
            level,
            table,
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
            .map(|club| place(nation, (club / size) as u32, club / size))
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

    /// Given two divisions that overlap: 900 and 700, and 800 and 600,
    /// When the clubs' standards are read,
    /// Then each is as far from its division's 800 or 700 as the nation is spread more than the
    ///      division, the square root of 1.25 times: neither limit decides it.
    #[test]
    fn overlapping_divisions_are_stretched_by_exactly_what_they_lack() {
        let ranges = [[900, 900], [700, 700], [800, 800], [600, 600]];

        let spreads = division_spreads(&divisions_of("ENG", &ranges, 2), &ranges);

        let stretch = 1.25_f64.sqrt();
        for (club, expected) in [
            (0, 800.0 + 100.0 * stretch),
            (1, 800.0 - 100.0 * stretch),
            (2, 700.0 + 100.0 * stretch),
            (3, 700.0 - 100.0 * stretch),
        ] {
            let standard = spreads[club].standard_reputation(ranges[club][0]);
            assert!(
                (standard - expected).abs() < 1e-9,
                "{standard}, not {expected}"
            );
        }
    }

    /// Given a nation whose every club has one reputation,
    /// When its two divisions' spreads are read,
    /// Then its clubs play at that reputation: there is no spread to measure, or to stretch.
    #[test]
    fn clubs_of_one_reputation_keep_it() {
        let ranges = [[600, 600]; 4];

        let spreads = division_spreads(&divisions_of("ENG", &ranges, 2), &ranges);

        assert_eq!(spreads, [DivisionSpread::UNCHANGED; 4]);
    }

    /// Given a national league, and a north and a south group sharing the level below it,
    /// When the groups' standards are read,
    /// Then each keeps its own average: they are two tables, not one.
    #[test]
    fn parallel_groups_are_each_spread_around_their_own_average() {
        let mut ranges = evenly(900, 700, 10);
        ranges.extend(evenly(650, 560, 10));
        ranges.extend(evenly(450, 360, 10));
        let places: Vec<Option<DivisionPlace>> = (0..30)
            .map(|club| place("ENG", u32::from(club >= 10), club / 10))
            .collect();

        let spreads = division_spreads(&places, &ranges);

        assert!((standards(&spreads, &ranges, 10..20).0 - 605.0).abs() < 1e-6);
        assert!((standards(&spreads, &ranges, 20..30).0 - 405.0).abs() < 1e-6);
        assert!(spreads[10].added_variance() > 0.0);
    }

    fn competition(
        id: &str,
        [kind, scope, format]: [&str; 3],
        priority: u32,
        participants: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id, "name": id, "type": kind, "scope": scope, "priority": priority,
            "format": { "kind": format }, "participants": participants,
        })
    }

    fn explicit(clubs: &[&str]) -> serde_json::Value {
        serde_json::json!({ "explicit": clubs })
    }

    const LEAGUE: [&str; 3] = ["League", "Domestic", "LeagueTable"];

    /// Where the clubs of `clubs`, each `(id, nation)` and weaker than the last, play by
    /// `competitions`.
    fn places(
        clubs: &[(&str, &str)],
        competitions: Vec<serde_json::Value>,
    ) -> Vec<Option<DivisionPlace>> {
        let file: CompetitionDefinitionFile =
            serde_json::from_value(serde_json::json!({ "competitions": competitions }))
                .expect("the competitions deserialize");
        let clubs = clubs
            .iter()
            .zip((0..900).rev().step_by(50))
            .map(
                |(&(id, nation), reputation)| super::super::competition_def::FieldClub {
                    id: id.to_string(),
                    nation: nation.to_string(),
                    reputation,
                    anonymous: false,
                },
            )
            .collect();
        places_in_competitions(&file, &CompetitionField::new(clubs, Vec::new()))
    }

    /// Given a package whose top division is a split season (two tables over the same clubs), its
    ///       second phase listed first, and whose second division takes the next clubs by
    ///       reputation,
    /// When its clubs are placed,
    /// Then each is in its division, the top clubs in one only, and a club in no league is in none.
    #[test]
    fn a_packages_clubs_are_placed_by_its_league_tables() {
        let clubs = ["a", "b", "c", "d", "e"].map(|id| (id, "AR"));
        let second = serde_json::json!({ "selector": {
            "kind": "topByReputation", "country": "AR", "count": 2,
            "excludeCompetitions": ["opening"],
        }});

        let placed = places(
            &clubs,
            vec![
                competition("closing", LEAGUE, 2, explicit(&["a", "b"])),
                competition("opening", LEAGUE, 1, explicit(&["a", "b"])),
                competition("second", LEAGUE, 3, second),
            ],
        );

        assert_eq!(
            placed,
            [
                place("AR", 1, 1),
                place("AR", 1, 1),
                place("AR", 3, 2),
                place("AR", 3, 2),
                None
            ]
        );
    }

    /// Given a league listed before a lower one that names one of its clubs too,
    /// When the clubs are placed,
    /// Then that club is in the higher league, whichever is listed first.
    #[test]
    fn a_club_in_two_tables_is_placed_in_the_higher() {
        let clubs = ["a", "b", "c"].map(|id| (id, "ENG"));

        let placed = places(
            &clubs,
            vec![
                competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                competition("second", LEAGUE, 2, explicit(&["b", "c"])),
            ],
        );

        assert_eq!(
            placed,
            [place("ENG", 1, 0), place("ENG", 1, 0), place("ENG", 2, 1)]
        );
    }

    /// Given competitions that each miss one thing a division is: a continental table, a domestic
    ///       league played as a knockout, and a domestic cup played as a table,
    /// When their clubs are placed,
    /// Then none is in a division.
    #[test]
    fn only_a_domestic_league_table_is_a_division() {
        for shape in [
            ["League", "Continental", "LeagueTable"],
            ["League", "Domestic", "Knockout"],
            ["Cup", "Domestic", "LeagueTable"],
        ] {
            let clubs = [("a", "ENG"), ("b", "ENG")];

            let placed = places(
                &clubs,
                vec![competition("other", shape, 0, explicit(&["a", "b"]))],
            );

            assert_eq!(placed, [None, None], "{shape:?}");
        }
    }

    /// Given a Welsh club in England's second division and a Welsh league of its own,
    /// When the clubs are placed,
    /// Then it is in England's pyramid, and Wales still has one division.
    #[test]
    fn a_club_abroad_plays_in_the_pyramid_of_its_league() {
        let clubs = [
            ("a", "ENG"),
            ("b", "ENG"),
            ("abroad", "WAL"),
            ("c", "ENG"),
            ("d", "WAL"),
            ("e", "WAL"),
        ];
        let of_country = |mut league: serde_json::Value, country: &str| {
            league["countryId"] = country.into();
            league
        };

        let placed = places(
            &clubs,
            vec![
                of_country(
                    competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                    "ENG",
                ),
                of_country(
                    competition("second", LEAGUE, 2, explicit(&["abroad", "c"])),
                    "ENG",
                ),
                of_country(
                    competition("welsh", LEAGUE, 1, explicit(&["d", "e"])),
                    "WAL",
                ),
            ],
        );

        assert_eq!(placed[2], place("ENG", 2, 1));
        assert_eq!(placed[4], place("WAL", 1, 2));
        let ranges = evenly(900, 400, 6);
        assert_eq!(
            division_spreads(&placed, &ranges)[4..],
            [DivisionSpread::UNCHANGED; 2]
        );
    }

    /// Given a league and a second division only one club is left for,
    /// When the clubs are placed,
    /// Then that club is in none: a league of one is never built, so it is no level either.
    #[test]
    fn a_league_too_small_to_be_built_is_not_a_division() {
        let clubs = ["a", "b", "c"].map(|id| (id, "ENG"));

        let placed = places(
            &clubs,
            vec![
                competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                competition(
                    "second",
                    LEAGUE,
                    2,
                    serde_json::json!({ "selector": {
                        "kind": "allInCountry", "country": "ENG",
                        "excludeCompetitions": ["first"],
                    }}),
                ),
            ],
        );

        assert_eq!(placed, [place("ENG", 1, 0), place("ENG", 1, 0), None]);
    }
}
