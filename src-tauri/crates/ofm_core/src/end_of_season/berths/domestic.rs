//! Promotion and relegation between a domestic competition and its sibling feeders.
//!
//! Distinct from [`super::pyramid`]: these movements are driven by declared berths between
//! competitions in the same country — regional groups merging into a central division — rather
//! than by adjacent rungs of one ladder.

use super::Timing;
use super::continental::{BerthFieldOptions, position_range, resolve_berth_fields};
use crate::promotion::{Direction, DivisionPlan};
use crate::world::ladder::is_ladder_table;
use domain::league::{
    Berth, BerthRule, CompetitionFormat, CompetitionScope, CompetitionType, League,
};
use std::collections::{HashMap, HashSet};

type Fields = HashMap<String, Vec<String>>;
type Feeder = (usize, HashSet<String>);

pub(super) fn eligible(source: &League, berth: &Berth) -> bool {
    source.rules.format == CompetitionFormat::LeagueTable
        && matches!(berth.rule, BerthRule::PositionRange { .. })
}

fn winners(division: &DivisionPlan, rule: &BerthRule) -> Vec<String> {
    match rule {
        BerthRule::PositionRange { from, to } => position_range(division.table.iter(), *from, *to)
            .cloned()
            .collect(),
        BerthRule::CupWinner | BerthRule::PlayoffWinner { .. } => Vec::new(),
    }
}

/// Domestic league-table fields populated from sibling regional berths
/// (e.g. several state leagues feeding one national "Central League").
/// Same cross-target exclusivity as the continental path, but `fallbackTo` is
/// not followed: a club that misses its primary target has nowhere to drop to
/// domestically, so it stays in its own league. Targets without incoming
/// berths are absent.
pub(super) fn domestic_fields(competitions: &[League], plan: &[DivisionPlan]) -> Fields {
    resolve_berth_fields(
        competitions,
        BerthFieldOptions {
            scope_match: |competition: &League| {
                competition.scope == CompetitionScope::Domestic
                    && competition.kind == CompetitionType::League
            },
            berth_eligible: eligible,
            fill_from: None,
            follow_fallback: false,
        },
        |index, _, rule| winners(&plan[index], rule),
    )
}

/// Merge berth-fed domestic league tables after the linear pyramid pass.
///
/// For each domestic `LeagueTable` that received a non-empty resolved field:
/// incoming berth winners replace the bottom K finishers so the league keeps
/// its authored size (survivors stay in their existing `participant_ids`
/// order; the entrants are appended). Those K dropouts are then given to
/// each feeder in turn — `winners.len()` clubs first, so the feeder keeps
/// its authored size — after each feeder drops the clubs it sent. Those
/// quotas cover every dropout, so no remainder is left over; a round-robin
/// backstop shares one out if that ever stops holding.
///
/// Both sides are read from the roster as it stands *now*, not from the frozen
/// table: a place-getter only moves while it is still registered with the
/// feeder that awarded it, and only a club still in the target can be
/// displaced. The linear pass runs first and rewrites those rosters,
/// so trusting the table alone would let a club the ladder already relegated
/// take a berth as well and finish the rollover on two tables.
///
/// If the target or any contributing `LeagueTable` feeder is still mid-season
/// (`is_league_season_ended` is false), the whole merge is skipped so a
/// hemisphere-foreign rollover cannot draw from an unfinished table or
/// duplicate a feeder's place-getters. Oversubscribed berths keep the
/// ranked feeder prefix (then berth order and standings) and leave
/// surplus place-getters in their feeder so they are not removed from both
/// tables. The final roster is capped to the target's authored length as a
/// backstop.
///
/// Leagues without incoming berths are left untouched. Must run after the
/// linear pyramid pass (which handles feeder-vs-lower-tier edges) and before
/// fixture regeneration.
pub(super) fn plan_domestic_berths(
    competitions: &[League],
    plan: &mut [DivisionPlan],
    fields: &Fields,
    timing: Timing,
) {
    // Keep even empty ranges: an unfinished feeder still holds the whole merge.
    let mut sources: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, source) in competitions.iter().enumerate() {
        for berth in &source.berths {
            if eligible(source, berth) && fields.contains_key(&berth.target) {
                let feeders = sources.entry(&berth.target).or_default();
                if feeders.last() != Some(&index) {
                    feeders.push(index);
                }
            }
        }
    }

    // A target can itself feed another target. Preserve the rollover's order,
    // testing registration against the roster left by each earlier exchange.
    for (target_index, target) in competitions.iter().enumerate() {
        if !is_ladder_table(target) {
            continue;
        }
        let Some(field) = fields.get(&target.id).filter(|field| !field.is_empty()) else {
            continue;
        };
        let Some(indices) = sources.get(target.id.as_str()) else {
            continue;
        };
        if timing == Timing::Rollover
            && (!crate::end_of_season::is_league_season_ended(target)
                || indices
                    .iter()
                    .any(|&i| !crate::end_of_season::is_league_season_ended(&competitions[i])))
        {
            continue;
        }

        let mut feeders: Vec<Feeder> = indices
            .iter()
            .copied()
            .filter(|&index| index != target_index)
            .filter_map(|index| {
                let registered: HashSet<_> = plan[index].roster.iter().collect();
                let qualifiers: HashSet<_> = competitions[index]
                    .berths
                    .iter()
                    .filter(|berth| {
                        berth.target == target.id && eligible(&competitions[index], berth)
                    })
                    .flat_map(|berth| winners(&plan[index], &berth.rule))
                    .filter(|club| registered.contains(club))
                    .collect();
                (!qualifiers.is_empty()).then_some((index, qualifiers))
            })
            .collect();

        // Persistence can reorder competitions. Higher tiers get scarce places
        // first, with the competition id breaking ties independently of list order.
        feeders.sort_by_key(|(index, _)| {
            super::tier_rank(competitions[*index].priority, &competitions[*index].id)
        });
        exchange(competitions, plan, target_index, feeders, field);
    }
}

fn exchange(
    competitions: &[League],
    plan: &mut [DivisionPlan],
    target_index: usize,
    mut feeders: Vec<Feeder>,
    field: &[String],
) {
    let target = &plan[target_index];
    let registered: HashSet<_> = target.roster.iter().collect();
    let feeder_rank: HashMap<&String, usize> = feeders
        .iter()
        .enumerate()
        .flat_map(|(rank, (_, winners))| winners.iter().map(move |club| (club, rank)))
        .collect();
    // Stable sort preserves the field's authored order within each feeder.
    let mut entrants: Vec<_> = field
        .iter()
        .filter(|club| feeder_rank.contains_key(*club) && !registered.contains(*club))
        .cloned()
        .collect();
    if entrants.is_empty() {
        return;
    }
    entrants.sort_by_key(|club| feeder_rank.get(club).copied().unwrap_or(usize::MAX));

    let mut eligible: Vec<_> = target
        .table
        .iter()
        .filter(|club| registered.contains(*club))
        .cloned()
        .collect();
    let dropouts = eligible.split_off(eligible.len().saturating_sub(entrants.len()));
    // Only winners actually taking a released place may leave their feeder.
    entrants.truncate(dropouts.len());
    let placed: HashSet<_> = entrants.iter().cloned().collect();
    feeders.retain_mut(|(_, winners)| {
        winners.retain(|club| placed.contains(club));
        !winners.is_empty()
    });
    let target_priority = competitions[target_index].priority;
    for (index, winners) in &feeders {
        let direction = Direction::between(competitions[*index].priority, target_priority, true);
        plan[*index].release(winners, direction);
    }

    // Each feeder takes back as many clubs as it sent. Retain the round-robin
    // backstop for any future rule that leaves places outside those quotas.
    let destinations = feeders
        .iter()
        .flat_map(|(index, winners)| std::iter::repeat_n(*index, winners.len()))
        .chain(feeders.iter().map(|(index, _)| *index).cycle());
    let mut rising = HashSet::new();
    let mut falling = HashSet::new();
    for (club, index) in dropouts.into_iter().zip(destinations) {
        let departing =
            match Direction::between(target_priority, competitions[index].priority, false) {
                Direction::Up => &mut rising,
                Direction::Down => &mut falling,
            };
        departing.insert(club.clone());
        plan[index].roster.push(club);
    }

    let target = &mut plan[target_index];
    let authored = target.roster.len();
    target.release(&rising, Direction::Up);
    target.release(&falling, Direction::Down);
    target.roster.extend(entrants);
    target.roster.truncate(authored);
}

// The isolated pass tests also supply synthetic fields and run without the ladder.
#[cfg(test)]
pub(super) fn resolve_domestic_berth_fields(game: &crate::game::Game) -> Fields {
    domestic_fields(&game.competitions, &super::divisions(&game.competitions))
}

#[cfg(test)]
pub(super) fn apply_domestic_berth_promotion_relegation(
    game: &mut crate::game::Game,
    fields: &Fields,
) {
    let mut plan = super::divisions(&game.competitions);
    plan_domestic_berths(&game.competitions, &mut plan, fields, Timing::Rollover);
    crate::promotion::apply_plan(&mut game.competitions, plan);
}

#[cfg(test)]
#[path = "domestic_tests.rs"]
mod tests;
