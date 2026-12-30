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

/// Which of two tiers ranks first: the lower `priority` number, and on a tie the lower id. Never the
/// order the competitions happen to be listed in, which a save does not preserve (#635, #1381): this
/// is the one rule every "most prestigious tier" choice in the berth code goes through.
fn tier_rank(priority: u32, id: &str) -> (u32, &str) {
    (priority, id)
}

use crate::promotion::{DivisionPlan, TableZones, apply_plan};
use domain::league::League;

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
    let fields = domestic::domestic_fields(competitions, &plan);
    pyramid::plan_pyramid(competitions, &mut plan, timing);
    domestic::plan_domestic_berths(competitions, &mut plan, &fields, timing);
    plan
}

pub(super) fn move_clubs(competitions: &mut [League]) {
    let plan = division_changes(competitions, Timing::Rollover);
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

#[cfg(test)]
mod zone_tests;
