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

/// Moves the clubs of the `closing` leagues. A country with an exchange that touches a league that
/// is not closing keeps every club where it is, for the day it closes as a whole.
pub(super) fn move_clubs(competitions: &mut [League], closing: &HashSet<String>) {
    let mut plan = division_changes(competitions, Timing::Rollover);
    let waiting: HashSet<Option<&str>> = competitions
        .iter()
        .zip(&plan)
        .filter(|(league, movement)| {
            !closing.contains(&league.id) && movement.roster != league.participant_ids
        })
        .map(|(league, _)| league.country_id.as_deref())
        .collect();
    for (league, movement) in competitions.iter().zip(&mut plan) {
        if waiting.contains(&league.country_id.as_deref()) {
            movement.roster.clone_from(&league.participant_ids);
        }
    }
    apply_plan(competitions, plan);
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
pub(crate) use continental::{feeders, field_from_last_finished};

#[cfg(test)]
mod zone_tests;
