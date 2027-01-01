//! End-of-season movement between competitions.
//!
//! Split by the question each part answers, because they had grown into one 2,369-line file:
//! [`pyramid`] moves clubs between adjacent rungs of a country's own ladder, [`domestic`] moves
//! them along declared berths between sibling competitions, and [`continental`] works out who
//! qualifies for a competition fed by berths.

mod continental;
mod domestic;
mod pyramid;

#[cfg(test)]
mod test_support;

use super::closing::country_key;
use super::season_has_started;
use crate::promotion::{DivisionPlan, TableZones, apply_plan};
use crate::world::ladder::division_order;
use domain::league::League;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Timing {
    // Show the stakes of finishing here even before the first kick-off.
    Preview,
    Rollover,
}

fn divisions(competitions: &[League]) -> Vec<DivisionPlan> {
    competitions.iter().map(DivisionPlan::new).collect()
}

fn division_changes(competitions: &[League], timing: Timing) -> Vec<DivisionPlan> {
    let mut plan = divisions(competitions);
    let ranked = division_order(competitions);
    let by_table = crate::world::ladder::league_divisions(competitions.iter());
    let fields = domestic::domestic_fields(competitions, &plan, &ranked, &by_table);
    pyramid::plan_pyramid(competitions, &mut plan, timing, &ranked, &by_table);
    domestic::plan_domestic_berths(competitions, &mut plan, &fields, timing, &ranked, &by_table);
    plan
}

/// The pairs of countries whose leagues exchange clubs along the promotion routes they declare.
pub(crate) struct ExchangeLinks<'a>(Vec<(&'a str, &'a str)>);

impl<'a> ExchangeLinks<'a> {
    /// The links of `tables`, without those of a source and a target that `still_linked` refuses.
    pub(crate) fn of(
        tables: &'a [League],
        still_linked: impl Fn(&League, &League) -> bool,
    ) -> Self {
        let leagues: std::collections::HashMap<&str, &'a League> = tables
            .iter()
            .filter(|table| crate::world::ladder::is_ladder_table(table))
            .map(|table| (table.id.as_str(), table))
            .collect();
        let divisions =
            std::cell::LazyCell::new(|| crate::world::ladder::league_divisions(tables.iter()));
        let mut links = Vec::new();
        for source in tables {
            if !leagues.contains_key(source.id.as_str()) {
                continue;
            }
            for berth in &source.berths {
                if let Some(&target) = leagues.get(berth.target.as_str())
                    && country_key(source) != country_key(target)
                    && still_linked(source, target)
                    && domestic::eligible(source, berth, &divisions)
                {
                    links.push((country_key(source), country_key(target)));
                }
            }
        }
        Self(links)
    }

    /// Adds every country linked to one of `countries`, through any number of others.
    pub(crate) fn spread(&self, countries: &mut HashSet<String>) {
        loop {
            let before = countries.len();
            for &(from, to) in &self.0 {
                if countries.contains(from) || countries.contains(to) {
                    countries.insert(from.to_string());
                    countries.insert(to.to_string());
                }
            }
            if countries.len() == before {
                return;
            }
        }
    }
}

/// Until both tables finish there is no movement plan to inspect. Follow declared
/// promotion routes first so neither end loses its results before the exchange. An older save can
/// have renewed one end alone: until that new season begins, its results are gone already.
/// `finished_during(table, partner)` tells that from a league whose first season opens later.
pub(super) fn wait_for_exchange_partners(
    tables: &[League],
    finished_during: impl Fn(&League, &League) -> bool,
    waiting: &mut HashSet<String>,
) {
    let under_way: HashSet<&str> = tables
        .iter()
        .filter(|table| crate::world::ladder::is_ladder_table(table) && season_has_started(table))
        .map(country_key)
        .collect();
    let renewed_alone = |table: &League, partner: &League| {
        table.season > partner.season
            && !under_way.contains(country_key(table))
            && finished_during(table, partner)
    };
    ExchangeLinks::of(tables, |source, target| {
        !renewed_alone(source, target) && !renewed_alone(target, source)
    })
    .spread(waiting);
}

/// Moves the clubs of the `closing` leagues. A country with an exchange that touches a league that
/// is not closing keeps every club where it is, for the day it closes as a whole. So does each
/// country it exchanges clubs with: half an exchange would leave one club in no league and another
/// in two.
pub(super) fn move_clubs(competitions: &mut [League], closing: &HashSet<String>) {
    let mut plan = division_changes(competitions, Timing::Rollover);
    let waiting = countries_that_wait(competitions, &plan, closing);
    for (league, movement) in competitions.iter().zip(&mut plan) {
        if waiting.contains(country_key(league)) {
            movement.roster.clone_from(&league.participant_ids);
        }
    }
    apply_plan(competitions, plan);
}

/// The countries of the leagues that change clubs and are not closing, and every country linked to
/// one of them by a club that moves, through any number of others.
fn countries_that_wait<'a>(
    competitions: &'a [League],
    plan: &[DivisionPlan],
    closing: &HashSet<String>,
) -> HashSet<&'a str> {
    let moves: Vec<HashSet<&String>> = competitions
        .iter()
        .zip(plan)
        .map(|(league, movement)| {
            let before: HashSet<&String> = league.participant_ids.iter().collect();
            let after: HashSet<&String> = movement.roster.iter().collect();
            before.symmetric_difference(&after).copied().collect()
        })
        .collect();
    let mut waiting: HashSet<&'a str> = competitions
        .iter()
        .zip(&moves)
        .filter(|(league, moving)| !closing.contains(&league.id) && !moving.is_empty())
        .map(|(league, _)| country_key(league))
        .collect();
    loop {
        let staying: HashSet<&String> = competitions
            .iter()
            .zip(&moves)
            .filter(|(league, _)| waiting.contains(country_key(league)))
            .flat_map(|(_, moving)| moving.iter().copied())
            .collect();
        let known = waiting.len();
        for (league, moving) in competitions.iter().zip(&moves) {
            if !moving.is_disjoint(&staying) {
                waiting.insert(country_key(league));
            }
        }
        if waiting.len() == known {
            return waiting;
        }
    }
}

pub(crate) fn table_zones(competitions: &[League]) -> impl Iterator<Item = TableZones> {
    division_changes(competitions, Timing::Preview)
        .into_iter()
        .map(DivisionPlan::zones)
}

pub use continental::{
    berth_qualified_entrants, competition_has_incoming_berths, continental_qualified_entrants,
    resolve_continental_fields,
};
pub(crate) use continental::{feeders, field_from_last_finished, has_room_for_every_berth};

#[cfg(test)]
mod zone_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Given two countryless tables with the same clubs, when one points to
    /// the other, then that internal berth does not link separate countries.
    #[test]
    fn a_berth_within_one_division_is_not_an_exchange() {
        let clubs = [("a", 4), ("b", 1)];
        let mut first = test_support::division("first", 0, "", &clubs);
        let mut last = test_support::division("last", 1, "", &clubs);
        first.country_id = None;
        last.country_id = None;
        first
            .berths
            .push(test_support::position_berth("last", 1, 1));
        let mut waiting = HashSet::from([String::from("last")]);
        wait_for_exchange_partners(&[first, last], |_, _| true, &mut waiting);
        assert!(!waiting.contains("first"));
    }
}
