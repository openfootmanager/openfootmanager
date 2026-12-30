//! Who qualifies for a competition fed by berths, and the fields those berths produce.
//!
//! Berth rules name a source competition and a rule for reading clubs out of it; this module
//! evaluates them. It covers continental qualification and the shared field resolution that
//! [`super::domestic`] also uses.
//!
//! The tests for this module live in `crates/ofm_core/tests/end_of_season_tests.rs`, because they
//! exercise it through the public re-exports rather than against its internals.

use super::tier_rank;
use crate::game::Game;
use domain::league::{Berth, BerthRule, CompetitionScope, CompetitionType, League};

/// Domestic league finishes that earn a continental berth — the top N of each
/// first division. Cup winners qualify on top of these.
const CONTINENTAL_LEAGUE_SLOTS: usize = 4;

/// The competition's declared regions, or — if it declares none — every region
/// present in the domestic competition set.
fn feeder_regions(game: &Game, competition: &League) -> std::collections::HashSet<String> {
    if competition.required_region_ids.is_empty() {
        game.competitions
            .iter()
            .filter_map(|source| source.region_id.clone())
            .collect()
    } else {
        competition.required_region_ids.iter().cloned().collect()
    }
}

/// The clubs that qualify for a continental competition next season, decided by
/// the domestic season just completed: the top finishers of each first division
/// in the competition's feeder regions, plus domestic cup winners. The field is
/// seeded by reputation and capped to the competition's size; a thin field is
/// topped up by reputation so the bracket keeps its shape.
///
/// This is what makes domestic results feed continental qualification — a club
/// that finishes top of its league then plays continental football, instead of
/// the field being frozen at world creation. Read from final standings, so call
/// it before regeneration resets them.
pub fn continental_qualified_entrants(game: &Game, competition: &League) -> Vec<String> {
    use std::collections::{BTreeMap, HashSet};

    let feeder_regions = feeder_regions(game, competition);
    let in_feeder = |c: &League| {
        c.region_id
            .as_deref()
            .is_some_and(|region| feeder_regions.contains(region))
    };

    let mut qualified: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // The first division of each feeder country is its lowest-priority league.
    let mut first_division: BTreeMap<&str, &League> = BTreeMap::new();
    for competition in &game.competitions {
        if competition.scope != CompetitionScope::Domestic
            || competition.kind != CompetitionType::League
            || !in_feeder(competition)
        {
            continue;
        }
        let Some(country) = competition.country_id.as_deref() else {
            continue;
        };
        first_division
            .entry(country)
            .and_modify(|best| {
                if tier_rank(competition.priority, &competition.id)
                    < tier_rank(best.priority, &best.id)
                {
                    *best = competition;
                }
            })
            .or_insert(competition);
    }
    for league in first_division.values() {
        for entry in league
            .sorted_standings()
            .into_iter()
            .take(CONTINENTAL_LEAGUE_SLOTS)
        {
            if seen.insert(entry.team_id.clone()) {
                qualified.push(entry.team_id);
            }
        }
    }

    // Domestic cup winners earn a berth too.
    for competition in &game.competitions {
        if competition.scope != CompetitionScope::Domestic
            || competition.kind != CompetitionType::Cup
            || !in_feeder(competition)
        {
            continue;
        }
        if let Some(winner) = cup_champion(game, competition)
            && seen.insert(winner.clone())
        {
            qualified.push(winner);
        }
    }

    seed_cap_and_fill(game, competition, qualified, seen)
}

/// Whether any competition awards a berth into `target_id` — i.e. continental
/// qualification for that competition is data-defined rather than inferred.
pub fn competition_has_incoming_berths(game: &Game, target_id: &str) -> bool {
    incoming_targets(&game.competitions).any(|target| target == target_id)
}

fn incoming_targets(competitions: &[League]) -> impl Iterator<Item = &str> {
    competitions
        .iter()
        .flat_map(|source| &source.berths)
        .flat_map(|berth| {
            std::iter::once(berth.target.as_str()).chain(berth.fallback_to.as_deref())
        })
}

/// Who won `cup`: its own bracket if it has been decided, otherwise, only if the cup has been
/// renewed for its next edition, the champion of the edition it last finished.
///
/// A cup is renewed before the rollover reads its winner, so by then its live bracket is the next,
/// unplayed one and the finished edition is only in the archive. An undecided bracket is not by
/// itself a renewed cup: a cup kept at the rollover because its final was postponed also has no
/// winner yet, and its archived edition is last season's, already credited. So the archive is read
/// only when the cup's season is past the season of its country's top division, which is the
/// edition the rollover is settling.
pub(crate) fn cup_champion(game: &Game, cup: &League) -> Option<String> {
    crate::world_cup::world_cup_champion(cup).or_else(|| {
        let settling = top_division_season(game, cup)?;
        if cup.season <= settling {
            return None;
        }
        crate::edition_archive::champion_of_latest_edition_before(
            &game.edition_archive,
            &cup.id,
            cup.season,
        )
        .map(str::to_string)
    })
}

/// The season of the first division of the cup's country: the edition being settled.
fn top_division_season(game: &Game, cup: &League) -> Option<u32> {
    let country = cup.country_id.as_deref()?;
    game.competitions
        .iter()
        .filter(|competition| {
            competition.kind == CompetitionType::League
                && competition.scope == CompetitionScope::Domestic
                && competition.country_id.as_deref() == Some(country)
        })
        .min_by_key(|competition| tier_rank(competition.priority, &competition.id))
        .map(|competition| competition.season)
}

/// The authored range is one-based and inclusive on both qualification routes.
pub(super) fn position_range<T>(
    rows: impl Iterator<Item = T>,
    from: u32,
    to: u32,
) -> impl Iterator<Item = T> {
    let start = (from as usize).saturating_sub(1);
    let count = to.saturating_sub(from).saturating_add(1) as usize;
    rows.skip(start).take(count)
}

/// Teams a single berth rule selects from a competition's finished results.
/// `PlayoffWinner` is scheduled and resolved separately (Phase C.3b).
fn evaluate_berth_rule(game: &Game, source: &League, rule: &BerthRule) -> Vec<String> {
    match rule {
        BerthRule::PositionRange { from, to } => {
            position_range(source.sorted_standings().into_iter(), *from, *to)
                .map(|entry| entry.team_id)
                .collect()
        }
        BerthRule::CupWinner => cup_champion(game, source).into_iter().collect(),
        BerthRule::PlayoffWinner { .. } => Vec::new(),
    }
}

/// Teams a single competition's results award to `target` via its berths.
fn berth_winners(game: &Game, source: &League, target_id: &str) -> Vec<String> {
    source
        .berths
        .iter()
        .filter(|berth| berth.target == target_id)
        .flat_map(|berth| evaluate_berth_rule(game, source, &berth.rule))
        .collect()
}

/// Continental field from data-defined berths: collect every competition's berth
/// winners for this target, then apply the same reputation seeding, field cap,
/// and top-up as the inferred path so a thin field still fills its bracket.
pub fn berth_qualified_entrants(game: &Game, target: &League) -> Vec<String> {
    use std::collections::HashSet;

    let mut qualified: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for source in &game.competitions {
        for team_id in berth_winners(game, source, &target.id) {
            if seen.insert(team_id.clone()) {
                qualified.push(team_id);
            }
        }
    }
    seed_cap_and_fill(game, target, qualified, seen)
}

pub(super) struct BerthFieldOptions<'a, S, E> {
    /// Which competitions may receive a field.
    pub(super) scope_match: S,
    /// Which of a source's berths award places on this path.
    pub(super) berth_eligible: E,
    /// Seed by reputation, cap to the field size, and top up a thin field.
    pub(super) fill_from: Option<&'a Game>,
    /// Whether a berth's `fallbackTo` also offers the club a place. Continental
    /// qualification cascades this way; domestic promotion does not, because a
    /// club that misses its target simply stays in its own league.
    pub(super) follow_fallback: bool,
}

/// Resolve every berth-fed field whose target matches `options.scope_match`,
/// honouring cross-target exclusivity: a club ends in the single most
/// prestigious matching target (lowest priority) it earns. When
/// `options.follow_fallback` is set, a berth's `fallbackTo` offers the club a
/// further target on the same terms. Each field is emitted in evaluation order
/// (source list, then that source's berths, then standings) so an
/// oversubscribed domestic cap keeps a stable prefix rather than HashMap
/// iteration. Returns `target_id -> field`; targets without incoming berths
/// are absent.
pub(super) fn resolve_berth_fields<S, E>(
    competitions: &[League],
    options: BerthFieldOptions<'_, S, E>,
    winners: impl Fn(usize, &League, &BerthRule) -> Vec<String>,
) -> std::collections::HashMap<String, Vec<String>>
where
    S: Fn(&League) -> bool,
    E: Fn(&League, &Berth) -> bool,
{
    use std::collections::{HashMap, HashSet};

    // Matching berth-fed targets, most prestigious (lowest priority) first.
    let incoming: HashSet<_> = incoming_targets(competitions).collect();
    let mut targets: Vec<&League> = competitions
        .iter()
        .filter(|competition| {
            (options.scope_match)(competition) && incoming.contains(competition.id.as_str())
        })
        .collect();
    targets.sort_by_key(|competition| tier_rank(competition.priority, &competition.id));
    let priority_of: HashMap<&str, u32> = targets
        .iter()
        .map(|c| (c.id.as_str(), c.priority))
        .collect();

    // Each club keeps the most prestigious target any of its berths award it,
    // whether it reached that target as a primary or as a fallback.
    let mut best: HashMap<String, (u32, String)> = HashMap::new();
    let mut consider = |club: &str, target: &str| {
        if let Some(&prio) = priority_of.get(target) {
            let slot = best
                .entry(club.to_string())
                .or_insert((u32::MAX, String::new()));
            // Equal priority is a real case (two competitions at one tier). A
            // strict `<` kept whichever target the competition vector listed
            // first, and a save reloads that vector in a different order.
            if tier_rank(prio, target) < tier_rank(slot.0, slot.1.as_str()) {
                *slot = (prio, target.to_string());
            }
        }
    };
    // Keep the first appearance even if a later berth wins. Re-evaluating each
    // table to replay this order would double the cost on every game payload.
    let mut order = Vec::new();
    let mut emitted = HashSet::new();
    for (index, source) in competitions.iter().enumerate() {
        for berth in &source.berths {
            if !(options.berth_eligible)(source, berth) {
                continue;
            }
            for winner in winners(index, source, &berth.rule) {
                consider(&winner, &berth.target);
                if options.follow_fallback
                    && let Some(fallback) = &berth.fallback_to
                {
                    consider(&winner, fallback);
                }
                if emitted.insert(winner.clone()) {
                    order.push(winner);
                }
            }
        }
    }

    let mut raw: HashMap<String, Vec<String>> = HashMap::new();
    for winner in order {
        if let Some((_, target)) = best.get(&winner) {
            raw.entry(target.clone()).or_default().push(winner);
        }
    }

    let mut fields = HashMap::new();
    for target in &targets {
        let qualified = raw.remove(&target.id).unwrap_or_default();
        let field = if let Some(game) = options.fill_from {
            seed_cap_and_fill(game, target, qualified, best.keys().cloned().collect())
        } else {
            qualified
        };
        fields.insert(target.id.clone(), field);
    }
    fields
}

/// Resolve every berth-fed continental field at once, honouring cross-target
/// exclusivity and the `fallbackTo` cascade: a club ends in the single most
/// prestigious target (lowest priority) it earns, and a berth's `fallbackTo`
/// is a lower-preference target used when the club doesn't earn the primary.
/// Returns `target_id -> field`; targets without incoming berths are absent
/// (the caller keeps the inferred path for those).
pub fn resolve_continental_fields(game: &Game) -> std::collections::HashMap<String, Vec<String>> {
    resolve_berth_fields(
        &game.competitions,
        BerthFieldOptions {
            scope_match: |competition: &League| competition.scope == CompetitionScope::Continental,
            berth_eligible: |_: &League, _: &Berth| true,
            fill_from: Some(game),
            follow_fallback: true,
        },
        |_, source, rule| evaluate_berth_rule(game, source, rule),
    )
}

/// Shared tail for both qualification paths: seed by reputation, cap to the
/// target's field size, and top up a thin field from the feeder regions.
fn seed_cap_and_fill(
    game: &Game,
    competition: &League,
    mut qualified: Vec<String>,
    seen: std::collections::HashSet<String>,
) -> Vec<String> {
    let field_size = competition.participant_ids.len().max(4);
    let feeder_regions = feeder_regions(game, competition);

    let reputation = |id: &str| {
        game.teams
            .iter()
            .find(|team| team.id == id)
            .map(|team| team.reputation)
            .unwrap_or(0)
    };
    qualified.sort_by(|a, b| reputation(b).cmp(&reputation(a)).then_with(|| a.cmp(b)));
    qualified.truncate(field_size);

    if qualified.len() < field_size {
        let mut fillers: Vec<_> = game
            .teams
            .iter()
            .filter(|team| !seen.contains(&team.id))
            .filter(|team| {
                feeder_regions.contains(game.region_for_country(&team.football_nation).as_str())
            })
            .collect();
        fillers.sort_by(|a, b| {
            b.reputation
                .cmp(&a.reputation)
                .then_with(|| a.id.cmp(&b.id))
        });
        for team in fillers {
            if qualified.len() >= field_size {
                break;
            }
            qualified.push(team.id.clone());
        }
    }

    qualified
}
