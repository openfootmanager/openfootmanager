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
    let mut by_country = HashMap::<_, Vec<_>>::new();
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
            by_country
                .entry(target.country_id.as_deref())
                .or_default()
                .push((tier.id, *target));
        }
    }
    // Parallel feeders can have different priorities. Either might share
    // its priority with an ordinary tier until both destinations resolve.
    for routes in by_country.values() {
        for &(source, target) in routes {
            let Some(selector) = &target.participants.selector else {
                continue;
            };
            let limit = selector.participant_limit();
            for &(other, destination) in routes {
                if source != other
                    && target.id != destination.id
                    && destination
                        .participants
                        .explicit
                        .as_ref()
                        .is_none_or(|clubs| clubs.len() <= limit)
                {
                    pending.extend([source, other]);
                }
            }
        }
    }
    pending
}
