//! The rule that keeps a pyramid a pyramid.
//!
//! Promotion, relegation, berths and the season rollover all move clubs between
//! a country's league tables. Whatever they do, every club has to end up in
//! exactly one of them, and each division has to keep the size it was authored
//! with. This is the one place that says so; the rollover tests and the season
//! harness both ask it rather than each keeping a copy.

use std::collections::{BTreeMap, BTreeSet};

use domain::league::{
    Berth, BerthRule, CompetitionFormat, CompetitionScope, CompetitionType, League,
};

use crate::game::Game;

/// First and last places settle the pair before any middle places. A middle-only
/// route implies promotion only when the other division offers no way back.
fn berth_links<'a>(peers: &[(usize, &'a League)]) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let targets = league_divisions(peers.iter().map(|&(_, league)| league));
    let mut above: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut middle = BTreeSet::new();
    for &(_, source) in peers
        .iter()
        .filter(|(_, league)| league.rules.format == CompetitionFormat::LeagueTable)
    {
        let id = source.id.as_str();
        let last = source.participant_ids.len();
        for berth in &source.berths {
            let target = berth.target.as_str();
            let BerthRule::PositionRange { from, to } = berth.rule else {
                continue;
            };
            if !targets.contains_key(target) || same_division(&targets, id, target) {
                continue;
            }
            if from == 1 {
                above.entry(id).or_default().insert(target);
            } else if (from as usize..=to as usize).contains(&last) {
                above.entry(target).or_default().insert(id);
            } else if (to as usize) < last {
                middle.insert((id, target));
            }
        }
    }
    for &(id, target) in &middle {
        if middle.contains(&(target, id))
            || above.get(target).is_some_and(|higher| higher.contains(id))
        {
            continue;
        }
        above.entry(id).or_default().insert(target);
    }
    above
}

/// A feeder can also be a target, so settle higher divisions first. Within one priority,
/// follow the links through the whole chain and ignore only mutually reachable claims
/// (loops). Taking the lowest ready id keeps independent choices stable across reloads.
pub(crate) fn division_order(competitions: &[League]) -> Vec<(usize, &League)> {
    let mut ranked: Vec<_> = competitions.iter().enumerate().collect();
    ranked.sort_unstable_by_key(|&(_, league)| (league.priority, league.id.as_str()));
    for peers in ranked.chunk_by_mut(|a, b| a.1.priority == b.1.priority) {
        if peers.len() < 2 {
            continue;
        }
        let mut above = berth_links(peers);
        if above.is_empty() {
            continue;
        }
        for &(_, league) in peers.iter() {
            let via = league.id.as_str();
            if let Some(higher) = above.get(via).cloned() {
                for parents in above.values_mut().filter(|set| set.contains(via)) {
                    parents.extend(higher.iter().copied());
                }
            }
        }
        let mut settled = BTreeSet::new();
        for start in 0..peers.len() {
            let next = peers[start..]
                .iter()
                .position(|&(_, league)| {
                    let id = league.id.as_str();
                    above.get(id).into_iter().flatten().all(|&higher| {
                        settled.contains(higher)
                            || above.get(higher).is_some_and(|set| set.contains(id))
                    })
                })
                .unwrap_or(0);
            peers[start..=start + next].rotate_right(1);
            let (_, chosen) = peers[start];
            settled.insert(chosen.id.as_str());
        }
    }
    ranked
}

/// Each country's domestic league tables in division order, highest first.
///
/// The one definition of what counts as such a table. Cups, continental
/// competitions and the World Cup are not on the ladder: they come and go with
/// their season, so holding them to a size or an existence would be wrong.
pub fn domestic_tables_by_country(game: &Game) -> BTreeMap<&str, Vec<&League>> {
    let mut tables_by_country: BTreeMap<&str, Vec<&League>> = BTreeMap::new();
    for (_, competition) in division_order(&game.competitions) {
        if !is_ladder_table(competition) {
            continue;
        }
        if let Some(country) = competition.country_id.as_deref() {
            tables_by_country
                .entry(country)
                .or_default()
                .push(competition);
        }
    }
    tables_by_country
}

/// Whether `competition` is a rung of a domestic pyramid: the country's own league competition,
/// played as a table, and so a league season. A cup is not a rung even when it draws from the same
/// clubs, and neither is a regional side-competition (which is why Brazil's state cups, `Cup` /
/// `Regional` / `GroupAndKnockout`, cannot reach the ladder or trip the pyramid's overlap check),
/// a continental competition or a World Cup qualifying group in the same format. The one
/// definition: the ladder, promotion and relegation, the season-end payouts and history ranking,
/// and the managers' records all ask it.
pub fn is_ladder_table(competition: &League) -> bool {
    is_ladder_shape(
        &competition.kind,
        &competition.scope,
        &competition.rules.format,
    )
}

/// [`is_ladder_table`] for a competition that is still a definition.
pub(crate) fn is_ladder_shape(
    kind: &CompetitionType,
    scope: &CompetitionScope,
    format: &CompetitionFormat,
) -> bool {
    *format == CompetitionFormat::LeagueTable
        && *kind == CompetitionType::League
        && *scope == CompetitionScope::Domestic
}

/// What a ladder table's level is read from, whether it is a league or still a definition.
#[derive(Debug, Clone, Copy)]
pub struct LadderTable<'a> {
    pub id: &'a str,
    pub priority: u32,
    pub berths: &'a [Berth],
    pub country_id: Option<&'a str>,
    pub clubs: &'a [String],
}

impl<'a> From<&'a League> for LadderTable<'a> {
    fn from(league: &'a League) -> Self {
        Self {
            id: &league.id,
            priority: league.priority,
            berths: &league.berths,
            country_id: league.country_id.as_deref(),
            clubs: &league.participant_ids,
        }
    }
}

pub(crate) fn league_divisions<'a>(
    leagues: impl Iterator<Item = &'a League>,
) -> BTreeMap<&'a str, &'a str> {
    receiving_divisions(
        leagues
            .filter(|league| is_ladder_table(league))
            .map(|league| {
                (
                    league.id.as_str(),
                    league.country_id.as_deref(),
                    league.participant_ids.as_slice(),
                )
            }),
    )
}

/// A place in another half is internal even if only one half receives external places.
/// The literal id check also covers self-targets in older saves.
pub(crate) fn same_division(divisions: &BTreeMap<&str, &str>, source: &str, target: &str) -> bool {
    source == target
        || divisions
            .get(source)
            .is_some_and(|id| Some(id) == divisions.get(target))
}

/// A berth names a table, but two domestic tables in the same country can be
/// halves of one receiving division. Use the lowest id only as a grouping key.
pub(crate) fn receiving_divisions<'a>(
    targets: impl Iterator<Item = (&'a str, Option<&'a str>, &'a [String])>,
) -> BTreeMap<&'a str, &'a str> {
    let mut targets: Vec<_> = targets.collect();
    targets.sort_unstable_by_key(|&(id, _, _)| id);
    let mut divisions = BTreeMap::new();
    let mut by_table = BTreeMap::new();
    for (id, country, clubs) in targets {
        if clubs.is_empty() {
            by_table.insert(id, id);
            continue;
        }
        let roster: BTreeSet<_> = clubs.iter().map(String::as_str).collect();
        let division = *divisions.entry((country, roster)).or_insert(id);
        by_table.insert(id, division);
    }
    by_table
}

/// Two halves can register the same field in different orders. Distinct fields feeding
/// one division must be disjoint, even when the shared club earns no place this season.
/// Return one witness per target, in the caller's stable feeder order.
pub(crate) fn partial_feeder_overlap<'a>(
    feeders: impl Iterator<Item = (usize, &'a [String])>,
) -> Option<(usize, usize, &'a str)> {
    let mut fields = BTreeSet::new();
    let mut registered = BTreeMap::new();
    for (index, clubs) in feeders {
        let roster: BTreeSet<_> = clubs.iter().map(String::as_str).collect();
        if fields.contains(&roster) {
            continue;
        }
        for &club in &roster {
            if let Some(other) = registered.insert(club, index) {
                return Some((other, index, club));
            }
        }
        fields.insert(roster);
    }
    None
}

/// The parallel regional groups among `tables`: each set of two or more that send clubs up, by
/// final position, into the same one of `tables`. A berth into anything else, a continental cup
/// say, is qualification and makes no group.
pub(crate) fn parallel_groups<'a>(
    tables: &[LadderTable<'a>],
    divisions: &BTreeMap<&'a str, &'a str>,
) -> Vec<Vec<LadderTable<'a>>> {
    let ids: BTreeSet<&str> = tables.iter().map(|table| table.id).collect();
    let mut feeders: BTreeMap<&str, Vec<LadderTable<'a>>> = BTreeMap::new();
    for table in tables {
        let targets: BTreeSet<&str> = table
            .berths
            .iter()
            .filter(|berth| matches!(berth.rule, BerthRule::PositionRange { .. }))
            .map(|berth| berth.target.as_str())
            .filter(|target| ids.contains(target) && !same_division(divisions, table.id, target))
            .map(|target| divisions.get(target).copied().unwrap_or(target))
            .collect();
        for target in targets {
            feeders.entry(target).or_default().push(*table);
        }
    }
    feeders
        .into_values()
        .filter(|group| group.len() > 1)
        .collect()
}

/// The level each of `tables` is on, by id, the lower the higher up its pyramid: its priority.
/// Parallel groups are on one level whatever priorities their author gave them, the highest of
/// theirs. A table in two of them puts both on that level.
pub fn ladder_levels<'a>(tables: &[LadderTable<'a>]) -> BTreeMap<&'a str, u32> {
    let mut levels: BTreeMap<&str, u32> = tables
        .iter()
        .map(|table| (table.id, table.priority))
        .collect();
    let divisions = receiving_divisions(
        tables
            .iter()
            .map(|table| (table.id, table.country_id, table.clubs)),
    );
    let groups = parallel_groups(tables, &divisions);
    // Until nothing moves: raising a table raises the other groups it is in.
    loop {
        let before = levels.clone();
        for group in &groups {
            if let Some(highest) = group.iter().map(|table| levels[table.id]).min() {
                levels.extend(group.iter().map(|table| (table.id, highest)));
            }
        }
        if levels == before {
            return levels;
        }
    }
}

/// Each ladder table's participant count, keyed by id: the "authored size" that
/// [`ladder_violations`] holds every later state to. Take it once, before
/// anything moves.
pub fn division_sizes(game: &Game) -> BTreeMap<String, usize> {
    domestic_tables_by_country(game)
        .into_values()
        .flatten()
        .map(|table| (table.id.clone(), table.participant_ids.len()))
        .collect()
}

/// Everything wrong with how `game`'s domestic league tables hold their clubs,
/// as messages. Empty means the ladder is sound.
///
/// Every club is registered with exactly one of its country's tables, every
/// division still has its authored size, and a split-season country's two halves
/// are still the same division played twice (identical rosters, not disjoint
/// ones).
pub fn ladder_violations(game: &Game, authored_sizes: &BTreeMap<String, usize>) -> Vec<String> {
    let mut violations = Vec::new();

    let mut clubs_by_nation: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for team in &game.teams {
        clubs_by_nation
            .entry(team.football_nation.as_str())
            .or_default()
            .insert(team.id.as_str());
    }

    let tables_by_country = domestic_tables_by_country(game);

    // Walking only the countries that still have a table would never notice a
    // country whose leagues vanished: a rollover test once passed with both
    // Argentine leagues deleted after every season. So the country sets are
    // compared first, and a missing one is a violation in its own right.
    let represented: BTreeSet<&str> = tables_by_country.keys().copied().collect();
    let expected: BTreeSet<&str> = clubs_by_nation.keys().copied().collect();
    for nation in expected.difference(&represented) {
        violations.push(format!("{nation} has clubs but no league table"));
    }
    for country in represented.difference(&expected) {
        violations.push(format!("{country} has a league table but no clubs"));
    }

    // A division that vanishes while its country keeps others would otherwise be
    // noticed only indirectly, by its clubs going missing.
    let current: BTreeSet<&str> = tables_by_country
        .values()
        .flatten()
        .map(|table| table.id.as_str())
        .collect();
    for id in authored_sizes.keys() {
        if !current.contains(id.as_str()) {
            violations.push(format!(
                "{id} was an authored division and is no longer a league table"
            ));
        }
    }

    for (country, tables) in &tables_by_country {
        let split_season = crate::nations::is_split_season_country(country);
        let mut union: BTreeSet<&str> = BTreeSet::new();

        for table in tables {
            let clubs: BTreeSet<&str> = table.participant_ids.iter().map(String::as_str).collect();
            if clubs.len() != table.participant_ids.len() {
                violations.push(format!(
                    "{} lists a club twice: {:?}",
                    table.id, table.participant_ids
                ));
            }
            match authored_sizes.get(&table.id) {
                Some(&size) if size != table.participant_ids.len() => violations.push(format!(
                    "{} changed size from {size} to {}",
                    table.id,
                    table.participant_ids.len()
                )),
                None => violations.push(format!("{} was not in the authored sizes", table.id)),
                Some(_) => {}
            }
            if !split_season && !union.is_disjoint(&clubs) {
                violations.push(format!(
                    "{} shares clubs with another {country} league",
                    table.id
                ));
            }
            union.extend(clubs);
        }

        if split_season {
            let first: BTreeSet<&str> = tables[0]
                .participant_ids
                .iter()
                .map(String::as_str)
                .collect();
            for table in &tables[1..] {
                let roster: BTreeSet<&str> =
                    table.participant_ids.iter().map(String::as_str).collect();
                if roster != first {
                    violations.push(format!("{country} halves drifted apart at {}", table.id));
                }
            }
        }

        if let Some(expected_clubs) = clubs_by_nation.get(country)
            && &union != expected_clubs
        {
            let missing: Vec<&&str> = expected_clubs.difference(&union).collect();
            let stray: Vec<&&str> = union.difference(expected_clubs).collect();
            violations.push(format!(
                "every {country} club must be in exactly one league table \
                 (in no table: {missing:?}, in a table but not a {country} club: {stray:?})"
            ));
        }
    }

    violations
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::world::test_fixtures::{manager_for, nation_team};
    use crate::world::{ensure_multi_competition_foundations_with, start_date_for_year};

    /// Two two-tier nations and an Argentine split-season one, at a division
    /// size of four — every shape the rule has to tell apart.
    fn small_world() -> Game {
        let mut teams = Vec::new();
        for (nation, count) in [("ENG", 8), ("ES", 8), ("AR", 4)] {
            for index in 0..count {
                teams.push(nation_team(
                    &format!("{}-{index:02}", nation.to_lowercase()),
                    nation,
                    1000 - index as u32,
                ));
            }
        }
        let clock = GameClock::new(
            start_date_for_year(2033)
                .expect("a valid start year")
                .into(),
        );
        let mut game = Game::new(clock, manager_for("eng-00"), teams, vec![], vec![], vec![]);
        ensure_multi_competition_foundations_with(&mut game, 4);
        game
    }

    fn table<'a>(game: &'a mut Game, id: &str) -> &'a mut League {
        game.competitions
            .iter_mut()
            .find(|competition| competition.id == id)
            .unwrap_or_else(|| panic!("{id} should exist"))
    }

    /// Given three regional groups ranked 1, 2 and 3 below two leagues, the middle one sending clubs
    ///       up to both and each of the others to one,
    /// When their levels are read,
    /// Then all three share the highest: the middle one ties the two pairs together.
    #[test]
    fn groups_that_share_a_table_are_on_one_level() {
        let up_to = |target: &str| Berth {
            target: target.to_string(),
            rule: BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        };
        let (to_west, to_both, to_east) = (
            [up_to("west-top")],
            [up_to("east-top"), up_to("west-top")],
            [up_to("east-top")],
        );
        fn rung<'a>(id: &'a str, priority: u32, berths: &'a [Berth]) -> LadderTable<'a> {
            LadderTable {
                id,
                priority,
                berths,
                country_id: None,
                clubs: &[],
            }
        }

        let levels = ladder_levels(&[
            rung("east-top", 0, &[]),
            rung("west-top", 0, &[]),
            rung("a", 1, &to_west),
            rung("b", 2, &to_both),
            rung("c", 3, &to_east),
        ]);

        assert_eq!(["a", "b", "c"].map(|id| levels[id]), [1, 1, 1]);
        assert_eq!(["east-top", "west-top"].map(|id| levels[id]), [0, 0]);
    }

    #[test]
    fn a_freshly_built_pyramid_has_no_violations() {
        let game = small_world();
        let sizes = division_sizes(&game);
        assert_eq!(ladder_violations(&game, &sizes), Vec::<String>::new());
    }

    #[test]
    fn a_club_registered_in_two_tables_of_one_country_is_a_violation() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        let intruder = table(&mut game, "eng-d2").participant_ids[0].clone();
        table(&mut game, "eng-d1").participant_ids[0] = intruder;

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations
                .iter()
                .any(|message| message.contains("shares clubs")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_club_missing_from_every_table_is_a_violation() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        table(&mut game, "eng-d2").participant_ids.pop();

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations
                .iter()
                .any(|message| message.contains("exactly one league table")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_division_that_changes_size_is_a_violation() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        table(&mut game, "eng-d1").participant_ids.pop();

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations
                .iter()
                .any(|message| message.contains("changed size")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_division_that_vanishes_while_its_country_keeps_others_is_reported_directly() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        game.competitions
            .retain(|competition| competition.id != "eng-d2");

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations.iter().any(|message| message.contains("eng-d2")
                && message.contains("no longer a league table")),
            "the vanished division must be named, not only implied by its clubs going missing: {violations:?}"
        );
    }

    #[test]
    fn the_authored_sizes_are_the_ladders_tables_and_not_the_cups() {
        let game = small_world();
        assert!(
            game.competitions
                .iter()
                .any(|competition| competition.id == "eng-cup"),
            "the world has a cup, so leaving it out of the sizes is a choice"
        );

        let sizes = division_sizes(&game);

        assert!(sizes.contains_key("eng-d1") && sizes.contains_key("eng-d2"));
        assert!(
            !sizes.contains_key("eng-cup"),
            "a cup comes and goes with its season and is not part of the ladder: {sizes:?}"
        );
    }

    #[test]
    fn a_club_listed_twice_in_one_table_is_a_violation() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        // Same length, so the size rule stays quiet and only this rule can fire.
        let first = table(&mut game, "eng-d1").participant_ids[0].clone();
        table(&mut game, "eng-d1").participant_ids[1] = first;

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations
                .iter()
                .any(|message| message.contains("lists a club twice")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_country_whose_leagues_all_vanish_is_a_violation() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        game.competitions
            .retain(|competition| competition.country_id.as_deref() != Some("AR"));

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations
                .iter()
                .any(|message| message.contains("AR has clubs but no league table")),
            "{violations:?}"
        );
    }

    #[test]
    fn split_season_halves_that_drift_apart_are_a_violation() {
        let mut game = small_world();
        let sizes = division_sizes(&game);
        // Argentina plays one division twice, as Apertura and Clausura; its cup
        // shares the country id but is not a league table.
        for half in ["ar-d1-apertura", "ar-d1-clausura"] {
            assert!(
                game.competitions
                    .iter()
                    .any(|competition| competition.id == half),
                "{half} should exist"
            );
        }
        table(&mut game, "ar-d1-clausura").participant_ids[0] = "ar-ghost".to_string();

        let violations = ladder_violations(&game, &sizes);

        assert!(
            violations
                .iter()
                .any(|message| message.contains("halves drifted apart")),
            "{violations:?}"
        );
    }
}
