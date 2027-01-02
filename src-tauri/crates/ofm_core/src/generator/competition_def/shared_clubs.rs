use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::{CompetitionDefinitionFile, DefinitionError, FeederRoute, FeedersByDivision};
use crate::world::ladder::{receiving_divisions, same_division};
use domain::league::{CompetitionFormat, CompetitionScope, CompetitionType};

// A regional league can award a domestic place too. As at rollover, only
// league tables of the same scope can be halves of the same competition.
fn feeder_divisions<'a>(
    file: &'a CompetitionDefinitionFile,
    participants: &'a HashMap<String, Vec<String>>,
    domestic: &BTreeMap<&'a str, &'a str>,
) -> BTreeMap<&'a str, &'a str> {
    let mut divisions = domestic.clone();
    for scope in [
        CompetitionScope::Regional,
        CompetitionScope::Continental,
        CompetitionScope::International,
    ] {
        let leagues = file.competitions.iter().filter(|league| {
            league.scope == scope
                && league.r#type == CompetitionType::League
                && league.format.kind == CompetitionFormat::LeagueTable
        });
        divisions.extend(receiving_divisions(leagues.map(|league| {
            (
                league.id.as_str(),
                league.country_id.as_deref(),
                participants[&league.id].as_slice(),
            )
        })));
    }
    divisions
}

/// A winner leaves both halves of its own division, but keeps its place
/// in an independent feeder. Compare only offers a club could actually earn.
pub(super) fn warn_about_offers(
    file: &CompetitionDefinitionFile,
    participants: &HashMap<String, Vec<String>>,
    divisions: &BTreeMap<&str, &str>,
    targets: &FeedersByDivision<'_>,
    warnings: &mut Vec<DefinitionError>,
) {
    if targets.len() < 2 {
        return;
    }
    let feeders_by_table = feeder_divisions(file, participants, divisions);
    let mut offers: BTreeMap<&str, Vec<(&str, &str, usize)>> = BTreeMap::new();
    for (&division, feeders) in targets {
        for (&league, route) in feeders {
            if !route.has_reachable_place {
                continue;
            }
            for club in &participants[league] {
                offers
                    .entry(club)
                    .or_default()
                    .push((league, division, route.index));
            }
        }
    }

    for (club, mut routes) in offers {
        // A league can award several places. Report the pair once, at the
        // same file regardless of which table or berth the author wrote first.
        routes.sort_unstable();
        let mut reported = BTreeSet::new();
        for (i, &(league, target, index)) in routes.iter().enumerate() {
            for &(other, destination, _) in &routes[..i] {
                if target == destination
                    || same_division(&feeders_by_table, league, other)
                    || !reported.insert((league, other))
                {
                    continue;
                }
                let mut warning = DefinitionError::new("be.warning.package.sharedClub", league)
                    .with("team", club)
                    .with("other", other);
                warning.competition_index = Some(index);
                warnings.push(warning);
            }
        }
    }
}

/// Only real results tell us who will return. A return is possible only if
/// some feeder can send an outsider, but it can then collide with any sibling.
pub(super) fn warn_about_returns(
    participants: &HashMap<String, Vec<String>>,
    division: &str,
    feeders: &BTreeMap<&str, FeederRoute<'_>>,
    warnings: &mut Vec<DefinitionError>,
) {
    let registered: HashSet<_> = participants[division].iter().collect();
    let arrivals_possible = feeders.iter().any(|(&id, route)| {
        route.has_reachable_place
            && participants[id]
                .iter()
                .any(|club| !registered.contains(club))
    });
    if !arrivals_possible {
        return;
    }
    for (&id, route) in feeders {
        let roster = &participants[id];
        if let Some(club) = roster
            .iter()
            .filter(|club| registered.contains(*club))
            .min()
        {
            let mut warning = DefinitionError::new("be.warning.package.blockedReturn", id)
                .with("team", club)
                .with("target", route.target);
            warning.competition_index = Some(route.index);
            warnings.push(warning);
        }
    }
}
