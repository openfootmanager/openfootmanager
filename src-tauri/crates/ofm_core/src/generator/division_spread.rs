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

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::competition_def::{
    CompetitionDefinitionFile, CompetitionField, ReputationBasis, resolve_definition_participants,
};
use super::generation::ability::expected_moments;
use crate::world::ladder::{LadderTable, ladder_levels};
use crate::world::{TOP_DIVISION_SIZE, division_lengths};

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

    /// The spread of a division whose clubs draw their reputations from `clubs`, in a nation of
    /// `divisions` levels whose clubs' reputations have the variance `nation_variance`.
    ///
    /// The stretch stops at the number of levels. That is what splitting one even spread takes
    /// away, and an author who writes two tight divisions far apart meant them tight: the gap
    /// between them must not be read as a spread each of them lacks.
    fn of_division(clubs: &[[u32; 2]], nation_variance: f64, divisions: usize) -> Self {
        let (centre, variance) = expected_moments(clubs.iter().copied());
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
    let variances: HashMap<&str, f64> = by_pyramid
        .into_iter()
        .map(|(pyramid, clubs)| (pyramid, expected_moments(clubs).1))
        .collect();
    let spreads: BTreeMap<&DivisionPlace, DivisionSpread> = by_division
        .iter()
        .map(|(place, clubs)| {
            let pyramid = place.pyramid.as_str();
            let spread =
                DivisionSpread::of_division(clubs, variances[pyramid], levels[pyramid].len());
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
///
/// A league that names no country is in no pyramid: the game treats each as a top flight of its
/// own, so its clubs have no other division to be measured with. When not one competition can be
/// built, the career builds its own leagues, and the clubs are placed in those.
pub(super) fn places_in_competitions(
    competitions: &CompetitionDefinitionFile,
    field: &CompetitionField,
) -> Vec<Option<DivisionPlace>> {
    let entrants = resolve_definition_participants(competitions, field, ReputationBasis::Stored);
    if !competitions.competitions.is_empty() && entrants.values().all(|clubs| clubs.len() < 2) {
        return places_in_foundations(
            field
                .clubs
                .iter()
                .map(|club| (club.nation.as_str(), club.reputation)),
        );
    }
    let mut tables: Vec<_> = competitions
        .competitions
        .iter()
        .enumerate()
        .filter(|(_, competition)| competition.is_ladder_table())
        .filter_map(|(table, league)| {
            let clubs = entrants.get(&league.id).filter(|clubs| clubs.len() >= 2)?;
            Some((table, league, league.country_id.as_deref()?, clubs))
        })
        .collect();
    tables.sort_by_key(|(_, league, ..)| league.priority);
    // Only the leagues that are built: two that feed one nobody can enter are not parallel groups.
    let levels = ladder_levels(
        &tables
            .iter()
            .map(|(_, league, _, clubs)| LadderTable {
                clubs: clubs.as_slice(),
                ..LadderTable::from(*league)
            })
            .collect::<Vec<_>>(),
    );
    let mut place_of: HashMap<&str, DivisionPlace> = HashMap::new();
    for (table, league, pyramid, clubs) in tables {
        for club in clubs {
            place_of
                .entry(club.as_str())
                .or_insert_with(|| DivisionPlace {
                    pyramid: pyramid.to_string(),
                    level: levels[league.id.as_str()],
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

/// Where each of `clubs`, its nation and the middle of its reputation range, plays in the leagues a
/// career builds when none are written for it: a nation's clubs ranked and cut by
/// [`TOP_DIVISION_SIZE`]. The career ranks them by the reputations they draw, so a few at a
/// boundary end up in the other division.
pub(super) fn places_in_foundations<'a>(
    clubs: impl IntoIterator<Item = (&'a str, u32)>,
) -> Vec<Option<DivisionPlace>> {
    let mut by_nation: BTreeMap<&str, Vec<(usize, u32)>> = BTreeMap::new();
    let mut count = 0;
    for (index, (nation, reputation)) in clubs.into_iter().enumerate() {
        by_nation
            .entry(nation)
            .or_default()
            .push((index, reputation));
        count += 1;
    }
    let mut places = vec![None; count];
    for (nation, mut ranked) in by_nation {
        ranked.sort_by_key(|&(_, reputation)| Reverse(reputation));
        let lengths = division_lengths(ranked.len(), TOP_DIVISION_SIZE);
        let mut ranked = ranked.into_iter();
        for (division, length) in lengths.into_iter().enumerate() {
            for (index, _) in ranked.by_ref().take(length) {
                places[index] = Some(DivisionPlace {
                    pyramid: nation.to_string(),
                    level: division as u32,
                    table: division,
                });
            }
        }
    }
    places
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

    fn of_country(country: &str, mut competition: serde_json::Value) -> serde_json::Value {
        competition["countryId"] = country.into();
        competition
    }

    /// `competition` with a berth for its champion in `target`.
    fn feeding(target: &str, mut competition: serde_json::Value) -> serde_json::Value {
        competition["berths"] = serde_json::json!([
            { "target": target, "rule": { "kind": "positionRange", "from": 1, "to": 1 } }
        ]);
        competition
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
            .zip((0..900).rev().step_by(20))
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
            [
                competition("closing", LEAGUE, 2, explicit(&["a", "b"])),
                competition("opening", LEAGUE, 1, explicit(&["a", "b"])),
                competition("second", LEAGUE, 3, second),
            ]
            .map(|league| of_country("AR", league))
            .into(),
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

    /// Given a selector picks the same clubs as the other half's explicit list,
    /// when the halves receive different regional winners, then the two regions
    /// share one level while each keeps its own table for reputation calculations.
    #[test]
    fn a_selected_half_and_an_explicit_half_share_their_feeders_level() {
        let clubs = ["a", "b", "n1", "n2", "s1", "s2"].map(|id| (id, "AR"));
        let strongest = serde_json::json!({ "selector": {
            "kind": "topByReputation", "country": "AR", "count": 2
        }});
        let placed = places(
            &clubs,
            [
                competition("opening", LEAGUE, 0, strongest),
                competition("closing", LEAGUE, 1, explicit(&["b", "a"])),
                feeding(
                    "opening",
                    competition("north", LEAGUE, 2, explicit(&["n1", "n2"])),
                ),
                feeding(
                    "closing",
                    competition("south", LEAGUE, 3, explicit(&["s1", "s2"])),
                ),
            ]
            .map(|league| of_country("AR", league))
            .into(),
        );
        assert_eq!(
            placed,
            [
                place("AR", 0, 0),
                place("AR", 0, 0),
                place("AR", 2, 2),
                place("AR", 2, 2),
                place("AR", 2, 3),
                place("AR", 2, 3),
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
            [
                competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                competition("second", LEAGUE, 2, explicit(&["b", "c"])),
            ]
            .map(|league| of_country("ENG", league))
            .into(),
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
                vec![of_country(
                    "ENG",
                    competition("other", shape, 0, explicit(&["a", "b"])),
                )],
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
        let placed = places(
            &clubs,
            vec![
                of_country(
                    "ENG",
                    competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                ),
                of_country(
                    "ENG",
                    competition("second", LEAGUE, 2, explicit(&["abroad", "c"])),
                ),
                of_country(
                    "WAL",
                    competition("welsh", LEAGUE, 1, explicit(&["d", "e"])),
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
            [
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
            ]
            .map(|league| of_country("ENG", league))
            .into(),
        );

        assert_eq!(placed, [place("ENG", 1, 0), place("ENG", 1, 0), None]);
    }

    /// Given an English league, and a league of English clubs that names no country, ranked below,
    /// When the clubs are placed,
    /// Then the second league is no division of England's, which still has one, and no club's
    ///      standard moves: the game treats a league of no country as a top flight of its own.
    #[test]
    fn a_league_of_no_country_is_in_nobodys_pyramid() {
        let clubs = ["a", "b", "c", "d"].map(|id| (id, "ENG"));

        let placed = places(
            &clubs,
            vec![
                of_country(
                    "ENG",
                    competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                ),
                competition("apart", LEAGUE, 2, explicit(&["c", "d"])),
            ],
        );

        assert_eq!(placed, [place("ENG", 1, 0), place("ENG", 1, 0), None, None]);
        assert_eq!(
            division_spreads(&placed, &evenly(900, 600, 4)),
            [DivisionSpread::UNCHANGED; 4]
        );
    }

    /// Given a national league fed by three regional groups that their author ranked 1, 2 and 3,
    /// When the clubs are placed,
    /// Then the groups are three tables of one level, so the pyramid has two levels, not four.
    #[test]
    fn regional_groups_of_different_priorities_share_a_level() {
        let clubs = ["a", "b", "n1", "n2", "s1", "s2", "e1", "e2"].map(|id| (id, "BR"));

        let placed = places(
            &clubs,
            [
                competition("national", LEAGUE, 0, explicit(&["a", "b"])),
                feeding(
                    "national",
                    competition("north", LEAGUE, 1, explicit(&["n1", "n2"])),
                ),
                feeding(
                    "national",
                    competition("south", LEAGUE, 2, explicit(&["s1", "s2"])),
                ),
                feeding(
                    "national",
                    competition("east", LEAGUE, 3, explicit(&["e1", "e2"])),
                ),
            ]
            .map(|league| of_country("BR", league))
            .into(),
        );

        assert_eq!(
            placed,
            [
                place("BR", 0, 0),
                place("BR", 0, 0),
                place("BR", 1, 1),
                place("BR", 1, 1),
                place("BR", 1, 2),
                place("BR", 1, 2),
                place("BR", 1, 3),
                place("BR", 1, 3),
            ]
        );
    }

    /// Given two divisions that both send clubs up to a league nobody can enter,
    /// When the clubs are placed,
    /// Then they keep a level each: that league is never built, so they are no parallel groups.
    #[test]
    fn leagues_feeding_one_that_is_never_built_keep_their_own_levels() {
        let clubs = ["a", "b", "c", "d"].map(|id| (id, "ENG"));
        let nobody =
            serde_json::json!({ "selector": { "kind": "allInCountry", "country": "ZZZ" } });

        let placed = places(
            &clubs,
            [
                competition("empty", LEAGUE, 0, nobody),
                feeding(
                    "empty",
                    competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                ),
                feeding(
                    "empty",
                    competition("second", LEAGUE, 2, explicit(&["c", "d"])),
                ),
            ]
            .map(|league| of_country("ENG", league))
            .into(),
        );

        assert_eq!(
            placed,
            [
                place("ENG", 1, 1),
                place("ENG", 1, 1),
                place("ENG", 2, 2),
                place("ENG", 2, 2),
            ]
        );
    }

    /// Given a second division that is the only league feeding the first, with a third below it,
    /// When the clubs are placed,
    /// Then all three keep their own level: one feeder is an ordinary division, not a group.
    #[test]
    fn a_single_feeder_keeps_its_own_level() {
        let clubs = ["a", "b", "c", "d", "e", "f"].map(|id| (id, "ENG"));

        let placed = places(
            &clubs,
            [
                competition("first", LEAGUE, 1, explicit(&["a", "b"])),
                feeding(
                    "first",
                    competition("second", LEAGUE, 2, explicit(&["c", "d"])),
                ),
                feeding(
                    "second",
                    competition("third", LEAGUE, 3, explicit(&["e", "f"])),
                ),
            ]
            .map(|league| of_country("ENG", league))
            .into(),
        );

        let levels: Vec<Option<u32>> = placed
            .iter()
            .map(|place| place.as_ref().map(|place| place.level))
            .collect();
        assert_eq!(levels, [1, 1, 2, 2, 3, 3].map(Some));
    }

    /// Given a package whose only competition is a cup nobody can enter,
    /// When its forty clubs are placed,
    /// Then they are in the two divisions the career builds for them.
    #[test]
    fn clubs_with_no_competition_to_play_are_placed_in_the_careers_own_leagues() {
        let ids: Vec<String> = (0..40).map(|club| format!("club-{club:02}")).collect();
        let clubs: Vec<(&str, &str)> = ids.iter().map(|id| (id.as_str(), "ENG")).collect();
        let nobody =
            serde_json::json!({ "selector": { "kind": "allInCountry", "country": "ZZZ" } });

        let placed = places(
            &clubs,
            vec![competition(
                "optional-cup",
                ["Cup", "Domestic", "Knockout"],
                0,
                nobody,
            )],
        );

        let (first, second) = placed.split_at(20);
        assert!(first.iter().all(|club| *club == place("ENG", 0, 0)));
        assert!(second.iter().all(|club| *club == place("ENG", 1, 1)));
    }

    /// Given a nation's clubs in no order, with another nation's between them,
    /// When they are placed in the leagues a career builds,
    /// Then each is in its own nation, and the twenty strongest are in the first division.
    #[test]
    fn a_careers_own_leagues_are_ranked_by_reputation() {
        let clubs = (0..40).flat_map(|club| [("ENG", 500 + club * 5), ("PT", 700)]);

        let placed = places_in_foundations(clubs);

        assert_eq!(placed[0], place("ENG", 1, 1));
        assert_eq!(placed[1], place("PT", 0, 0));
        assert_eq!(placed[38], place("ENG", 1, 1));
        assert_eq!(placed[40], place("ENG", 0, 0));
        assert_eq!(placed[78], place("ENG", 0, 0));
        assert_eq!(placed[79], place("PT", 1, 1));
    }
}
