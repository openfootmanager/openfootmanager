use super::{BerthRule, CompetitionDefinitionFile, LadderTable};
use std::collections::{HashMap, HashSet};

/// A patch can name a table supplied by its base, or select the clubs for
/// one half from the base. In either case only the merged world can decide
/// whether the two tables are halves. It runs the full priority check again.
pub(super) fn awaiting_base<'a>(
    file: &'a CompetitionDefinitionFile,
    tiers: &[LadderTable<'a>],
) -> HashSet<&'a str> {
    let definitions: HashMap<_, _> = file
        .competitions
        .iter()
        .map(|table| (table.id.as_str(), table))
        .collect();
    let mut pending = HashSet::new();
    let mut feeders = HashMap::<_, HashSet<&str>>::new();
    let mut selected = HashSet::new();
    for tier in tiers {
        for berth in tier.berths {
            if !matches!(berth.rule, BerthRule::PositionRange { .. }) {
                continue;
            }
            let Some(target) = definitions.get(berth.target.as_str()) else {
                pending.insert(tier.id);
                continue;
            };
            if !target.is_ladder_table() {
                continue;
            }
            // Only defer the tie in question. A selector on another rung
            // cannot settle a conflict between two explicit destinations.
            let tie = (tier.country_id, tier.priority, target.country_id.as_deref());
            feeders.entry(tie).or_default().insert(tier.id);
            if target.participants.selector.is_some() {
                selected.insert(tie);
            }
        }
    }
    for (tie, sources) in feeders {
        if sources.len() > 1 && selected.contains(&tie) {
            pending.extend(sources);
        }
    }
    pending
}
