//! Promotion and relegation between a domestic competition and its sibling feeders.
//!
//! Distinct from [`super::pyramid`]: these movements are driven by declared berths between
//! competitions in the same country — regional groups merging into a central division — rather
//! than by adjacent rungs of one ladder.

use super::Timing;
use super::continental::{BerthFieldOptions, position_range, resolve_berth_fields};
use crate::end_of_season::{division_roster, is_league_season_ended};
use crate::promotion::{Direction, DivisionPlan, ranked_participants};
use crate::world::ladder::{is_ladder_table, partial_feeder_overlap};
use domain::league::{
    Berth, BerthRule, CompetitionFormat, CompetitionScope, CompetitionType, League,
};
use std::collections::{BTreeMap, HashMap, HashSet};

type Fields = HashMap<String, Vec<String>>;

pub(super) fn eligible(source: &League, berth: &Berth) -> bool {
    // Older careers can predate the package rule against a self-target.
    source.rules.format == CompetitionFormat::LeagueTable
        && source.id != berth.target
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
pub(super) fn domestic_fields(
    competitions: &[League],
    plan: &[DivisionPlan],
    ranked: &[(usize, &League)],
) -> Fields {
    resolve_berth_fields(
        competitions,
        ranked,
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

/// After the ladder, each still-registered place-getter exchanges with one
/// remaining bottom finisher. Keep division order, then berth order and finish
/// within each feeder. Both halves of a division record the same transfers.
pub(super) fn plan_domestic_berths(
    competitions: &[League],
    plan: &mut [DivisionPlan],
    fields: &Fields,
    timing: Timing,
    ranked: &[(usize, &League)],
) {
    if fields.is_empty() {
        return;
    }

    let divisions = receiving_tables(competitions, |id| fields.contains_key(id));
    // Keep even empty ranges: an unfinished feeder still holds the whole merge.
    let mut sources: HashMap<&str, Vec<usize>> = HashMap::new();
    for &(index, source) in ranked {
        for berth in &source.berths {
            if eligible(source, berth)
                && let Some(&division) = divisions.get(berth.target.as_str())
            {
                let feeders = sources.entry(division).or_default();
                if feeders.last() != Some(&index) {
                    feeders.push(index);
                }
            }
        }
    }

    for &(target_index, target) in ranked {
        let Some(field) = fields.get(&target.id).filter(|field| !field.is_empty()) else {
            continue;
        };
        let Some(indices) = divisions
            .get(target.id.as_str())
            .and_then(|division| sources.get(division))
        else {
            continue;
        };
        let tables = division_tables(competitions, target_index, indices);
        // Old careers can predate the package check. Refuse the whole exchange
        // even if this year's winners happen to be distinct.
        if indices.len() > 1
            && partial_feeder_overlap(
                indices
                    .iter()
                    .map(|&i| (i, competitions[i].participant_ids.as_slice())),
            )
            .is_some()
        {
            warn_refusal(
                competitions,
                &tables,
                timing,
                "feeder rosters partially overlap",
            );
            continue;
        }
        if timing == Timing::Rollover
            && tables
                .values()
                .flatten()
                .any(|&i| !is_league_season_ended(&competitions[i]))
        {
            warn_refusal(
                competitions,
                &tables,
                timing,
                "a league has not finished its season",
            );
            continue;
        }
        let entrants = accepted_winners(competitions, plan, target_index, indices, field);
        if !entrants.is_empty()
            && let Err(reason) =
                exchange(competitions, plan, target_index, &tables, entrants, ranked)
        {
            warn_refusal(competitions, &tables, timing, reason);
        }
    }
}

fn warn_refusal(
    competitions: &[League],
    tables: &HashMap<usize, Vec<usize>>,
    timing: Timing,
    reason: &str,
) {
    if timing == Timing::Rollover {
        let leagues: std::collections::BTreeSet<_> = tables
            .values()
            .flatten()
            .map(|&index| {
                let league = &competitions[index];
                format!("{} ({})", league.name, league.id)
            })
            .collect();
        log::warn!(
            "[end-of-season] no domestic exchange for {}: {reason}",
            leagues.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
}

pub(super) fn receiving_tables(
    competitions: &[League],
    targeted: impl Fn(&str) -> bool,
) -> BTreeMap<&str, &str> {
    crate::world::ladder::receiving_divisions(
        competitions
            .iter()
            .filter(|league| is_ladder_table(league) && targeted(&league.id))
            .map(|league| {
                (
                    league.id.as_str(),
                    league.country_id.as_deref(),
                    league.participant_ids.as_slice(),
                )
            }),
    )
}

/// Use the original registrations, before any linked exchange. A half without
/// berths still shares its division's roster. Cups played as tables can have
/// exactly the same clubs without being another phase of the league.
fn division_tables(
    competitions: &[League],
    target: usize,
    feeders: &[usize],
) -> HashMap<usize, Vec<usize>> {
    let mut divisions: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    for index in feeders.iter().copied().chain([target]) {
        divisions
            .entry(division_roster(&competitions[index]))
            .or_default()
            .push(index);
    }
    let mut tables = HashMap::new();
    for (clubs, active) in divisions {
        let mut halves = active.clone();
        for (other, league) in competitions.iter().enumerate() {
            if league.kind != CompetitionType::League
                || league.rules.format != CompetitionFormat::LeagueTable
                || league.participant_ids.len() != clubs.len()
                || active.contains(&other)
            {
                continue;
            }
            let same_league = active.iter().any(|&i| {
                let source = &competitions[i];
                source.kind == CompetitionType::League
                    && league.scope == source.scope
                    && league.country_id == source.country_id
            });
            if same_league && division_roster(league) == clubs {
                halves.push(other);
            }
        }
        for index in active {
            tables.insert(index, halves.clone());
        }
    }
    tables
}

fn accepted_winners(
    competitions: &[League],
    plan: &[DivisionPlan],
    target: usize,
    indices: &[usize],
    field: &[String],
) -> Vec<(usize, String)> {
    // The field decides eligibility only. A club's first mention there may
    // come from another table awarding a place in a different competition.
    let mut available: HashSet<_> = field.iter().collect();
    for club in &plan[target].roster {
        available.remove(club);
    }
    let mut entrants = Vec::new();
    for &index in indices {
        let source = &competitions[index];
        let registered: HashSet<_> = plan[index].roster.iter().collect();
        for club in source
            .berths
            .iter()
            .filter(|berth| berth.target == competitions[target].id && eligible(source, berth))
            .flat_map(|berth| winners(&plan[index], &berth.rule))
        {
            if registered.contains(&club) && available.remove(&club) {
                entrants.push((index, club));
            }
        }
    }
    entrants
}

fn exchange(
    competitions: &[League],
    plan: &mut [DivisionPlan],
    target: usize,
    tables: &HashMap<usize, Vec<usize>>,
    entrants: Vec<(usize, String)>,
    ranked: &[(usize, &League)],
) -> Result<(), &'static str> {
    let mut eligible = ranked_participants(&plan[target]);
    let dropouts = eligible.split_off(eligible.len().saturating_sub(entrants.len()));
    // Zip before releasing anyone: surplus qualifiers keep their registrations.
    let swaps: Vec<_> = entrants.into_iter().zip(dropouts).collect();
    // Check every return before anyone leaves. A club registered with another
    // sibling would create overlapping groups even if its own destination is clear.
    let returning: HashSet<_> = swaps.iter().map(|(_, club)| club).collect();
    for (&index, halves) in tables {
        for &half in halves {
            let roster = &plan[half].roster;
            let registered: HashSet<_> = roster.iter().collect();
            if registered.len() != roster.len() {
                return Err("a league already registers a club twice");
            }
            if index != target && !registered.is_disjoint(&returning) {
                return Err("a returning club is already registered in a feeder");
            }
        }
    }
    for ((source, winner), returning) in &swaps {
        if tables[source]
            .iter()
            .any(|&i| !plan[i].roster.contains(winner))
            || tables[&target]
                .iter()
                .any(|&i| !plan[i].roster.contains(returning) || plan[i].roster.contains(winner))
        {
            return Err("the linked tables no longer agree on the clubs moving");
        }
    }
    for ((source, winner), returning) in swaps {
        let outward = Direction::between(&competitions[source], &competitions[target], ranked);
        let inward = Direction::between(&competitions[target], &competitions[source], ranked);
        replace(plan, &tables[&source], &winner, &returning, outward);
        replace(plan, &tables[&target], &returning, &winner, inward);
    }
    Ok(())
}

fn replace(
    plan: &mut [DivisionPlan],
    tables: &[usize],
    leaving: &str,
    joining: &str,
    direction: Direction,
) {
    let departures = HashSet::from([leaving.to_owned()]);
    for &index in tables {
        plan[index].release(&departures, direction);
        plan[index].roster.push(joining.to_owned());
    }
}

// The isolated pass tests also supply synthetic fields and run without the ladder.
#[cfg(test)]
pub(super) fn resolve_domestic_berth_fields(game: &crate::game::Game) -> Fields {
    domestic_fields(
        &game.competitions,
        &super::divisions(&game.competitions),
        &super::division_order(&game.competitions),
    )
}

#[cfg(test)]
pub(super) fn apply_domestic_berth_promotion_relegation(
    game: &mut crate::game::Game,
    fields: &Fields,
) {
    let mut plan = super::divisions(&game.competitions);
    plan_domestic_berths(
        &game.competitions,
        &mut plan,
        fields,
        Timing::Rollover,
        &super::division_order(&game.competitions),
    );
    crate::promotion::apply_plan(&mut game.competitions, plan);
}

#[cfg(test)]
#[path = "domestic_tests.rs"]
mod tests;
