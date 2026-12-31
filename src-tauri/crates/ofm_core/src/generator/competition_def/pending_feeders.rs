use super::{BerthRule, CompetitionDefinition, CompetitionDefinitionFile, SelectorKind};
use crate::world::ladder::{LadderTable, same_division};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A base can add clubs to a country or region. Once the patch resolves,
/// championsOf can only change if its source can change.
/// Until then, even a fixed list may need club rankings from the base.
fn changing_tables(file: &CompetitionDefinitionFile, resolved: bool) -> HashSet<&str> {
    let mut changing = HashSet::new();
    loop {
        let before = changing.len();
        for table in &file.competitions {
            let Some(selector) = &table.participants.selector else {
                continue;
            };
            if !resolved
                || selector.kind != SelectorKind::ChampionsOf
                || selector
                    .source_competition
                    .as_deref()
                    .is_some_and(|id| changing.contains(id))
            {
                changing.insert(table.id.as_str());
            }
        }
        if before == changing.len() {
            return changing;
        }
    }
}

fn permits_half(table: &CompetitionDefinition, other: &CompetitionDefinition) -> bool {
    let Some(selector) = &table.participants.selector else {
        return true;
    };
    !selector.effective_exclusions().contains(&other.id)
        && other
            .participants
            .explicit
            .as_ref()
            .is_none_or(|clubs| clubs.len() <= selector.participant_limit())
}

/// Only defer a pair that could send clubs from outside into one division.
/// A base can change either end of a berth. The merged world checks both again.
pub(super) fn awaiting_base<'a>(
    file: &'a CompetitionDefinitionFile,
    tiers: &[LadderTable<'a>],
    divisions: &BTreeMap<&str, &str>,
    resolved: bool,
) -> HashSet<&'a str> {
    let definitions: HashMap<_, _> = file
        .competitions
        .iter()
        .map(|table| (table.id.as_str(), table))
        .collect();
    let changing = changing_tables(file, resolved);
    let mut pending = HashSet::new();
    let mut by_country = HashMap::<_, Vec<_>>::new();
    for tier in tiers {
        for berth in tier.berths {
            if !matches!(berth.rule, BerthRule::PositionRange { .. }) {
                continue;
            }
            let Some(&target) = definitions.get(berth.target.as_str()) else {
                pending.insert(tier.id);
                continue;
            };
            if !target.is_ladder_table() || tier.id == target.id {
                continue;
            }
            let target_can_change = changing.contains(target.id.as_str());
            let unsettled = target_can_change || changing.contains(tier.id);
            if !unsettled && same_division(divisions, tier.id, &target.id) {
                continue;
            }
            by_country
                .entry(target.country_id.as_deref())
                .or_default()
                .push((tier.id, target, target_can_change, unsettled));
        }
    }
    // Each changing route gets a turn on the left. Its sibling can have a
    // different priority if the feeder ties with an ordinary league.
    for routes in by_country.values() {
        for &(source, target, target_can_change, unsettled) in routes {
            if !unsettled {
                continue;
            }
            for &(other, destination, ..) in routes {
                if source != other
                    && (target_can_change || same_division(divisions, &target.id, &destination.id))
                    && permits_half(target, destination)
                    && permits_half(destination, target)
                {
                    pending.extend([source, other]);
                }
            }
        }
    }
    pending
}
