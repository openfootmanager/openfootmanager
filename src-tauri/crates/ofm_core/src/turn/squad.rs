use crate::game::Game;
use crate::player_rating::{
    effective_rating_for_assignment, formation_slots, natural_ovr, positional_fit_for_assignment,
    team_slots_for,
};
use crate::stable_hash::stable_hash;
use domain::player::Position as DomainPosition;
use engine::{
    BreakSpeed, CounterPressDuration, DefensiveLine, DefensiveShape, MarkingStyle, PlayStyle,
    PlayerData, PlayerRole as EnginePlayerRole, Position, PressingIntensity, TacticsBuildUpStyle,
    TacticsConfig, TacticsPitchWidth, TeamData, Tempo,
};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Domain → Engine conversion with starting XI / bench split
// ---------------------------------------------------------------------------

/// Match day and Sim Lab share this mapping. Every club style must have an explicit
/// engine counterpart so a new style cannot silently become `Balanced`.
pub fn domain_to_engine_play_style(style: &domain::team::PlayStyle) -> PlayStyle {
    use domain::team::PlayStyle as ClubStyle;
    match style {
        ClubStyle::Balanced => PlayStyle::Balanced,
        ClubStyle::Attacking => PlayStyle::Attacking,
        ClubStyle::Defensive => PlayStyle::Defensive,
        ClubStyle::Possession => PlayStyle::Possession,
        ClubStyle::Counter => PlayStyle::Counter,
        ClubStyle::HighPress => PlayStyle::HighPress,
    }
}

#[cfg(test)]
pub(crate) fn build_team_with_bench(game: &Game, team_id: &str) -> (TeamData, Vec<PlayerData>) {
    let club = crate::match_day_eligibility::club_players(&game.players, team_id);
    build_team_with_bench_from(game, team_id, &club, None)
}

/// [`build_team_with_bench`] for a caller that already holds the club's players (`club`), so a
/// fixture's kick-off finds them once for the team, the bench and the set-piece takers.
pub(crate) fn build_team_with_bench_from(
    game: &Game,
    team_id: &str,
    club: &[&domain::player::Player],
    lookups: Option<&super::matchday_lookups::MatchdayLookups>,
) -> (TeamData, Vec<PlayerData>) {
    let team = game.teams.iter().find(|t| t.id == team_id);
    let (name, play_style, tactics) = match team {
        Some(t) => (
            t.name.clone(),
            domain_to_engine_play_style(&t.play_style),
            domain_to_engine_tactics(&t.tactics_phase),
        ),
        None => (
            "Unknown".into(),
            PlayStyle::Balanced,
            TacticsConfig::default(),
        ),
    };

    let player_roles = team.map(|t| &t.player_roles);
    // `deployed` is the granular slot the player occupies; `None` for the bench,
    // where the player's own position is used instead. The engine's coarse
    // position is derived from this so a player fielded out of position (e.g. a
    // striker at centre-back) is simulated in the position they actually play.
    let convert_player = |p: &domain::player::Player, deployed: Option<&DomainPosition>| {
        let playing_at = deployed.unwrap_or(&p.natural_position);
        let role = domain_to_engine_role(&effective_role(player_roles, p, playing_at));
        to_engine_player(p, role, deployed)
    };

    let selection = match_day_selection(game, team_id, club, lookups);
    let formation = selection.formation;
    let slots = selection.slots;
    let starting_xi = selection
        .eleven
        .into_iter()
        .enumerate()
        .map(|(slot_index, p)| convert_player(p, slots.get(slot_index)))
        .collect();
    let bench = selection
        .bench
        .into_iter()
        .map(|p| convert_player(p, None))
        .collect();

    let team_data = TeamData {
        id: team_id.to_string(),
        name,
        formation,
        play_style,
        players: starting_xi,
        tactics,
    };

    (team_data, bench)
}

/// Who plays and who waits for `team_id`'s next match, as the match picks them: the eleven slot
/// by slot (entry `i` plays formation slot `i`) and the bench, best first. The kick-off and the
/// Tactics screen's lineup projection both read this, so the screen shows the side that will play.
pub(crate) struct MatchDaySelection<'a> {
    /// The formation the eleven lines up in: the club's own, or 4-4-2 for a club with none. The one
    /// default every reader of the selection shares.
    pub(crate) formation: String,
    /// The slots the eleven lines up in, entry `i` for slot `i`: the formation's own, each moved
    /// where the club's manager moved it (`team_slots_for`). The one list the pick, the strength
    /// and the kick-off read.
    pub(crate) slots: Vec<DomainPosition>,
    pub(crate) eleven: Vec<&'a domain::player::Player>,
    pub(crate) bench: Vec<&'a domain::player::Player>,
}

/// [`MatchDaySelection`] for `team_id`, from `club` (the club's players).
pub(crate) fn match_day_selection<'a>(
    game: &Game,
    team_id: &str,
    club: &[&'a domain::player::Player],
    lookups: Option<&super::matchday_lookups::MatchdayLookups>,
) -> MatchDaySelection<'a> {
    let team = game.teams.iter().find(|t| t.id == team_id);
    let formation = team.map_or("4-4-2", |t| t.formation.as_str());
    // The manager's moves are the managed club's: an AI-run club (its manager has left, or it never
    // had the user) fields its formation's own slots, in the pick and in the deployment alike.
    let is_user_team = game.manager.team_id.as_deref() == Some(team_id);
    let slots = if is_user_team {
        team_slots_for(team, formation)
    } else {
        formation_slots(formation)
    };
    let saved_xi_ids = team.map_or(&[] as &[String], |t| t.starting_xi_ids.as_slice());
    let eligible = crate::match_day_eligibility::eligible_among(club);
    let available_players: Vec<_> = eligible
        .iter()
        .copied()
        .filter(|p| p.injury.is_none())
        .collect();

    // The user manages their own XI by hand (saved_xi_ids); AI clubs are managed
    // by a reputation-driven policy that picks a first-choice XI and rotates for
    // load management. Gate on the user team explicitly, NOT on "saved XI empty",
    // so the human's early-career auto-built XI stays reputation-independent.
    let mut eleven = if is_user_team {
        select_starting_xi(saved_xi_ids, &available_players, &slots)
    } else {
        let quality = team_management_quality(game, team);
        // The same club must name the same side however often this is called for
        // one fixture, so the manager's misjudgements are seeded from the club and
        // the date rather than rolled fresh. A new matchday is a new judgement.
        let seed = selection_seed(
            team_id,
            &game.clock.current_date.format("%Y-%m-%d").to_string(),
        );
        let load = fixture_load_among(game, team_id, lookups);
        ai_select_starting_xi(&available_players, formation, quality, seed, load)
    };
    // Both select_starting_xi and ai_select_starting_xi return a slot-aligned XI
    // (entry i plays formation slot i), so the list index is the deployed slot.
    fill_from_the_treatment_room(&eligible, &slots, &mut eleven);
    let used_ids: HashSet<&str> = eleven.iter().map(|player| player.id.as_str()).collect();
    let mut bench: Vec<&domain::player::Player> = available_players
        .into_iter()
        .filter(|player| !used_ids.contains(player.id.as_str()))
        .collect();
    bench.sort_by(|left, right| {
        natural_ovr(right)
            .partial_cmp(&natural_ovr(left))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    MatchDaySelection {
        formation: formation.to_string(),
        slots,
        eleven,
        bench,
    }
}

/// The role `player` plays where he is playing (`playing_at`: his slot if he starts, his natural
/// position on the bench). A stored role counts only where that position admits it, the same rule
/// the player's own role command enforces; stored roles can outlive it (AI roles are chosen against
/// a coarse bucket, and anyone's can go stale when the side changes), and then he plays the
/// position's standard role.
pub(crate) fn effective_role(
    roles: Option<&HashMap<String, domain::team::PlayerRole>>,
    player: &domain::player::Player,
    playing_at: &DomainPosition,
) -> domain::team::PlayerRole {
    roles
        .and_then(|roles| roles.get(&player.id))
        .filter(|role| playing_at.admits_role(role))
        .cloned()
        .unwrap_or_default()
}

/// Replace, in place, only the saved starters the pool policy benches (youth outside the
/// match-day pool). Injured seniors keep their slot: the kick-off side's one-match
/// replacement for them must not become the manager's saved lineup.
pub(crate) fn reconcile_user_starting_xi(game: &mut Game, team_id: &str) {
    if game.manager.team_id.as_deref() != Some(team_id) {
        return;
    }
    let eligible: HashSet<&str> =
        crate::match_day_eligibility::match_day_eligible_players(&game.players, team_id)
            .into_iter()
            .map(|p| p.id.as_str())
            .collect();
    let benched_youth: HashSet<String> = game
        .players
        .iter()
        .filter(|p| {
            p.team_id.as_deref() == Some(team_id)
                && p.squad_role == domain::player::SquadRole::Youth
                && !eligible.contains(p.id.as_str())
        })
        .map(|p| p.id.clone())
        .collect();
    let Some(saved) = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.starting_xi_ids.clone())
        .filter(|ids| ids.iter().any(|id| benched_youth.contains(id)))
    else {
        return;
    };

    refill_saved_slots(game, team_id, saved, &benched_youth);
}

/// Saves `saved` as the user's eleven with each slot held by one of `gone`, who can no longer be
/// picked, given to the player the match-day side fields there, or, when that is one of the other
/// starters, to the best one for it who has no slot. Everyone else keeps his slot.
pub(crate) fn refill_saved_slots(
    game: &mut Game,
    team_id: &str,
    saved: Vec<String>,
    gone: &HashSet<String>,
) {
    let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) else {
        return;
    };
    team.starting_xi_ids.clone_from(&saved);
    let club = crate::match_day_eligibility::club_players(&game.players, team_id);
    let side = match_day_selection(game, team_id, &club, None);
    let mut lineup = saved.clone();
    for (index, (id, slot)) in saved.iter().zip(&side.slots).enumerate() {
        if !gone.contains(id) {
            continue;
        }
        let has_no_slot = |player: &&&domain::player::Player| !lineup.contains(&player.id);
        let replacement = side.eleven.get(index).filter(has_no_slot).or_else(|| {
            side.eleven
                .iter()
                .chain(&side.bench)
                .filter(has_no_slot)
                .max_by(|left, right| compare_for_the_slot(left, right, slot))
        });
        if let Some(replacement) = replacement {
            lineup[index].clone_from(&replacement.id);
        }
    }
    lineup.retain(|id| !gone.contains(id));
    if let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) {
        team.starting_xi_ids = lineup;
    }
}

/// Make a short XI up to the number of slots the formation asks for, drawing on
/// players who are carrying an injury.
///
/// Selection proper only ever considers fit players, so this runs on what it
/// leaves behind: it can add nobody a manager would have picked anyway. It
/// exists because a side has to be put out. Handed a side with nobody in it the
/// engine indexes a player who is not there and brings the whole day down; and
/// handed a short one it never counts the missing men, since an absent position
/// group falls back to a fixed rating and absent roles borrow whoever is left.
/// So neither fielding nobody nor fielding four is a thing the simulation can
/// be trusted to punish. A club that cannot name eleven fit players plays its
/// walking wounded instead, least serious knock first.
///
/// A club with no registered players at all still comes back empty. That is a
/// broken save rather than an injury crisis, and papering over it here would
/// only hide it.
fn fill_from_the_treatment_room<'a>(
    eligible: &[&'a domain::player::Player],
    slots: &[DomainPosition],
    starting_players: &mut Vec<&'a domain::player::Player>,
) {
    let wanted = slots.len().min(11);
    if starting_players.len() >= wanted {
        return;
    }

    let mut used: HashSet<&str> = starting_players.iter().map(|p| p.id.as_str()).collect();
    let already_named = starting_players.len();
    for slot in slots.iter().take(wanted).skip(already_named) {
        let best = eligible
            .iter()
            .copied()
            .filter(|p| p.injury.is_some() && !used.contains(p.id.as_str()))
            .min_by(|left, right| {
                let days = |p: &domain::player::Player| {
                    p.injury.as_ref().map_or(0, |injury| injury.days_remaining)
                };
                days(left).cmp(&days(right)).then_with(|| {
                    effective_rating_for_assignment(right, slot)
                        .partial_cmp(&effective_rating_for_assignment(left, slot))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            });

        let Some(player) = best else {
            break; // The treatment room is empty too — field what we have.
        };
        used.insert(player.id.as_str());
        starting_players.push(player);
    }

    reseat_by_position(slots, starting_players);
}

/// Put a topped-up eleven back into the slots its players actually fit.
///
/// Selection filled the formation from the front with the fit players it had,
/// so the vacancies a top-up fills are whatever slots were left over at the
/// back — in a 4-4-2, up front. Appending there would play an injured keeper at
/// centre-forward with an outfielder in goal in his place. Who plays is already
/// decided; this only decides where, slot by slot, by the same condition-free
/// fit the AI's first-choice eleven is picked on.
fn reseat_by_position(
    slots: &[DomainPosition],
    starting_players: &mut Vec<&domain::player::Player>,
) {
    let mut unseated = std::mem::take(starting_players);
    for slot in slots.iter().take(unseated.len()) {
        let best = unseated
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| {
                compare_goalkeeper_fit(left, right, slot).then_with(|| {
                    positional_fit_for_assignment(left, slot)
                        .partial_cmp(&positional_fit_for_assignment(right, slot))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            })
            .map(|(index, _)| index);
        if let Some(index) = best {
            starting_players.push(unseated.remove(index));
        }
    }
}

/// The eleven the match-day rule picks for `slots` when nobody has chosen one, entry `i` for slot
/// `i`, as kick-off picks it for a manager with no saved eleven: the best of the healthy for each
/// slot in turn, then the treatment room for what they leave open. `club` is one club's players, and
/// only those `can_be_picked` admits are considered.
pub(crate) fn best_eleven_for<'a>(
    club: &[&'a domain::player::Player],
    slots: &[DomainPosition],
    can_be_picked: impl Fn(&str) -> bool,
) -> Vec<&'a domain::player::Player> {
    let mut eligible = crate::match_day_eligibility::eligible_among(club);
    eligible.retain(|player| can_be_picked(&player.id));
    let healthy: Vec<_> = eligible
        .iter()
        .copied()
        .filter(|player| player.injury.is_none())
        .collect();
    let mut eleven = auto_select_starting_xi(&healthy, slots);
    fill_from_the_treatment_room(&eligible, slots, &mut eleven);
    eleven
}

fn select_starting_xi<'a>(
    saved_xi_ids: &[String],
    available_players: &[&'a domain::player::Player],
    slots: &[DomainPosition],
) -> Vec<&'a domain::player::Player> {
    let players_by_id: HashMap<&str, &domain::player::Player> = available_players
        .iter()
        .map(|player| (player.id.as_str(), *player))
        .collect();

    // Count the distinct saved starters that are still available.
    let mut seen_saved = HashSet::new();
    let valid_saved = saved_xi_ids
        .iter()
        .filter(|id| players_by_id.contains_key(id.as_str()) && seen_saved.insert((*id).clone()))
        .count();

    // Too few of the saved XI remain valid — rebuild a fresh, slot-aligned XI.
    if valid_saved < 8 {
        return auto_select_starting_xi(available_players, slots);
    }

    let slot_count = slots.len().min(11);
    let mut chosen: Vec<Option<&domain::player::Player>> = vec![None; slot_count];
    let mut used_ids: HashSet<String> = HashSet::new();

    // Pass 1: keep each available saved starter at the slot it was saved in, so
    // the result is indexed by slot (chosen[i] plays formation slot i).
    for (slot_index, chosen_slot) in chosen.iter_mut().enumerate() {
        if let Some(player) = saved_xi_ids
            .get(slot_index)
            .and_then(|id| players_by_id.get(id.as_str()))
            && used_ids.insert(player.id.clone())
        {
            *chosen_slot = Some(*player);
        }
    }

    // Pass 2: fill any slot vacated by an unavailable saved starter (e.g. an
    // injured goalkeeper) with the best-fit remaining player FOR THAT SLOT, so
    // the lineup never loses a position and stays slot-aligned.
    for (slot_index, chosen_slot) in chosen.iter_mut().enumerate() {
        if chosen_slot.is_some() {
            continue;
        }
        let slot = &slots[slot_index];
        let unused = available_players
            .iter()
            .copied()
            .filter(|player| !used_ids.contains(&player.id));
        let best = best_for_the_slot(unused, slot);
        if let Some(player) = best {
            used_ids.insert(player.id.clone());
            *chosen_slot = Some(player);
        }
    }

    // If a slot could not be filled (fewer available players than slots), fall
    // back to a contiguous slot-aligned selection. flatten()ing a list with a
    // gap would shift later starters into earlier slots and break the caller's
    // index->slot mapping.
    if chosen.iter().any(Option::is_none) {
        return auto_select_starting_xi(available_players, slots);
    }

    chosen.into_iter().map(Option::unwrap).collect()
}

/// Who fills `slot` better today, in the saved eleven and in the side that kicks off alike.
fn compare_for_the_slot(
    left: &domain::player::Player,
    right: &domain::player::Player,
    slot: &DomainPosition,
) -> std::cmp::Ordering {
    compare_goalkeeper_fit(left, right, slot).then_with(|| {
        effective_rating_for_assignment(left, slot)
            .partial_cmp(&effective_rating_for_assignment(right, slot))
            .unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// Who of `candidates` fills `slot` best today (`compare_for_the_slot`); nobody when there are none.
pub(crate) fn best_for_the_slot<'a>(
    candidates: impl Iterator<Item = &'a domain::player::Player>,
    slot: &DomainPosition,
) -> Option<&'a domain::player::Player> {
    candidates.max_by(|left, right| compare_for_the_slot(left, right, slot))
}

/// A natural keeper covers the goalkeeper slot before outfield rating matters.
/// With no keeper available, retain the emergency outfielder fallback.
fn compare_goalkeeper_fit(
    left: &domain::player::Player,
    right: &domain::player::Player,
    slot: &DomainPosition,
) -> std::cmp::Ordering {
    let is_keeper = |player: &domain::player::Player| {
        *slot == DomainPosition::Goalkeeper && player.natural_position == DomainPosition::Goalkeeper
    };
    is_keeper(left).cmp(&is_keeper(right))
}

fn auto_select_starting_xi<'a>(
    available_players: &[&'a domain::player::Player],
    slots: &[DomainPosition],
) -> Vec<&'a domain::player::Player> {
    let mut used_ids = HashSet::new();
    let mut starting_xi = Vec::with_capacity(11);

    for slot in slots.iter().take(11) {
        let unused = available_players
            .iter()
            .copied()
            .filter(|player| !used_ids.contains(&player.id));
        let best_player = best_for_the_slot(unused, slot);

        let Some(player) = best_player else {
            break;
        };

        used_ids.insert(player.id.clone());
        starting_xi.push(player);
    }

    starting_xi
}

/// Maps a club's reputation to a 0.0–1.0 management-quality score. Generated club
/// reputations span roughly 300 (lower divisions) to 900 (elite). Quality drives
/// how proactively the AI rotates for player freshness.
fn management_quality(reputation: u32) -> f64 {
    (((reputation as f64) - 300.0) / 600.0).clamp(0.0, 1.0)
}

/// Maps a manager's overall rating (≈30–95) to a 0.0–1.0 management-quality score.
fn management_quality_from_rating(rating: u8) -> f64 {
    ((f64::from(rating) - 30.0) / 65.0).clamp(0.0, 1.0)
}

/// Resolves the AI management quality for a team: the linked manager's rating when
/// one is hired (manager-specific skill), otherwise the club's reputation as a
/// proxy. Defaults to a mid value when the team can't be found.
fn team_management_quality(game: &Game, team: Option<&domain::team::Team>) -> f64 {
    let Some(team) = team else {
        return management_quality(500);
    };

    if let Some(manager_id) = &team.manager_id
        && let Some(manager) = game.managers.iter().find(|m| &m.id == manager_id)
    {
        return management_quality_from_rating(manager.rating());
    }

    management_quality(team.reputation)
}

/// Whether this club plays again soon after the match it is picking a side for.
///
/// This is what makes resting a merely tired player worth fielding a weaker one.
/// On a normal week the next match is seven days off and a tired first eleven
/// recovers by then; on a congested run it is three or four, and it does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FixtureLoad {
    Normal,
    Congested,
}

/// A club that plays again within this many days of a match is on a congested
/// run. Midweek to weekend is three or four days; weekend to weekend is seven.
///
/// Deliberately not training's congestion rule ("two fixtures in the coming
/// week"). That is counted the morning *after* a match, when the day's fixture
/// has already been played; asked at kick-off it would count today's match as
/// well, and every ordinary weekend-to-weekend season would read as congested.
const CONGESTED_WITHIN_DAYS: i64 = 4;

/// See [`FixtureLoad`]. Compares ISO dates as strings — they sort and match
/// correctly that way — so nothing is parsed per fixture: this runs twice for
/// every match in the world, and a populated world holds tens of thousands of
/// fixtures.
pub(crate) fn fixture_load(game: &Game, team_id: &str) -> FixtureLoad {
    load_of(
        fixtures_due_soon(game)
            .any(|fixture| fixture.home_team_id == team_id || fixture.away_team_id == team_id),
    )
}

/// [`fixture_load`] for a matchday that has already found the clubs with a match soon
/// (`lookups`); `None` asks the fixtures themselves.
pub(crate) fn fixture_load_among(
    game: &Game,
    team_id: &str,
    lookups: Option<&super::matchday_lookups::MatchdayLookups>,
) -> FixtureLoad {
    match lookups {
        Some(lookups) => load_of(lookups.is_congested(team_id)),
        None => fixture_load(game, team_id),
    }
}

fn load_of(plays_again_soon: bool) -> FixtureLoad {
    if plays_again_soon {
        FixtureLoad::Congested
    } else {
        FixtureLoad::Normal
    }
}

/// Every club that plays again within [`CONGESTED_WITHIN_DAYS`], found in one pass over the
/// world's fixtures. A matchday asks the question of two clubs per match, and a populated world
/// holds tens of thousands of fixtures, so it asks once and reads the answer; it asks again when
/// a match it applied added fixtures (a knockout round's successor).
pub(crate) fn clubs_with_a_match_soon(game: &Game) -> HashSet<String> {
    fixtures_due_soon(game)
        .flat_map(|fixture| [&fixture.home_team_id, &fixture.away_team_id])
        .cloned()
        .collect()
}

/// The scheduled fixtures in the next [`CONGESTED_WITHIN_DAYS`] days, in every competition in play.
fn fixtures_due_soon(game: &Game) -> impl Iterator<Item = &domain::league::Fixture> {
    use domain::league::FixtureStatus;

    let today = game.clock.current_date;
    let soon: Vec<String> = (1..=CONGESTED_WITHIN_DAYS)
        .map(|days| {
            (today + chrono::Duration::days(days))
                .format("%Y-%m-%d")
                .to_string()
        })
        .collect();
    let (first_day, last_day) = (soon[0].clone(), soon[soon.len() - 1].clone());
    // Both collections, not the usual "competitions, else the legacy slot". A
    // side is picked *during* simulation, and `simulate_competition_day_with_capture`
    // moves the competition being played out of `game.competitions` into
    // `game.league` for the length of it, leaving an empty default behind. Reading
    // `competitions` alone would miss that competition's own next round — a
    // league's midweek fixture — which is the commonest congested run there is.
    // Outside simulation the legacy slot mirrors one of the competitions, and a
    // fixture seen twice cannot change an `any`.
    //
    // Every competition counts, followed or not: one calendar rule for every club (#869), as
    // in training's matchday and taper.
    game.competitions
        .iter()
        .chain(game.league.iter())
        .flat_map(|competition| competition.fixtures.iter())
        // The window test comes first and costs two string comparisons.
        .filter(move |fixture| fixture.date >= first_day && fixture.date <= last_day)
        .filter(move |fixture| soon.contains(&fixture.date))
        .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
}

/// One club's judgement for one matchday. Derived rather than rolled, so asking
/// for the same fixture's lineup twice gives the same answer — the builder runs
/// on both match paths and must not name a different side each time.
fn selection_seed(team_id: &str, date: &str) -> u64 {
    stable_hash(date.as_bytes(), stable_hash(team_id.as_bytes(), 0))
}

/// How wrong this manager is about this player today, as −1.0 ..= 1.0.
fn judgement_noise(seed: u64, player_id: &str) -> f64 {
    let hash = stable_hash(player_id.as_bytes(), seed);
    let unit = (hash >> 11) as f64 / (1u64 << 53) as f64;
    unit * 2.0 - 1.0
}

/// The first-choice eleven a club fields from its match-day pool `eligible` when nobody is tired:
/// the best eleven of its healthy players, with the walking wounded called up only for the slots
/// no healthy player fills ([`fill_from_the_treatment_room`], the rule kick-off applies). The
/// board's Club OVR for one match reads it (`club_rating`), so an injured player never displaces a
/// healthy one there either.
pub(crate) fn first_choice_eleven_fielded<'a>(
    eligible: &[&'a domain::player::Player],
    formation: &str,
) -> Vec<&'a domain::player::Player> {
    let healthy: Vec<&domain::player::Player> = eligible
        .iter()
        .copied()
        .filter(|player| player.injury.is_none())
        .collect();
    let mut eleven = first_choice_eleven(&healthy, formation);
    fill_from_the_treatment_room(eligible, &formation_slots(formation), &mut eleven);
    eleven
}

/// The eleven a club would pick if nobody were tired: for each formation slot in
/// turn, the best condition-free positional fit not already chosen, returned in
/// slot order.
///
/// Step one of the AI's team selection, and also what AI training reads to judge
/// how fresh its first eleven is — the two must agree on who that eleven is, or
/// the controller steers on players who never start (a spare keeper, most
/// often). Ties break on id so the answer does not depend on the order the
/// squad happens to be stored in.
pub(crate) fn first_choice_eleven<'a>(
    available_players: &[&'a domain::player::Player],
    formation: &str,
) -> Vec<&'a domain::player::Player> {
    let mut chosen: Vec<&'a domain::player::Player> = Vec::with_capacity(11);
    for slot in formation_slots(formation).iter().take(11) {
        let best = available_players
            .iter()
            .copied()
            .filter(|player| !chosen.iter().any(|picked| picked.id == player.id))
            .max_by(|left, right| {
                compare_goalkeeper_fit(left, right, slot).then_with(|| {
                    positional_fit_for_assignment(left, slot)
                        .partial_cmp(&positional_fit_for_assignment(right, slot))
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then_with(|| right.id.cmp(&left.id))
                })
            });
        let Some(player) = best else {
            break;
        };
        chosen.push(player);
    }
    chosen
}

/// Reputation-aware AI lineup selection.
///
/// Step 1 picks the first-choice XI purely on condition-free positional fit, so a
/// club always fields its best players when fresh. Step 2 rests the tired ones.
///
/// What management quality buys is **judgement, not willingness**. A weak manager
/// notices fatigue later (`rest_threshold`) and is a worse judge of who can
/// deputise (`misjudgement`) — but every manager wants to win, so none of them
/// deliberately sends out a player who cannot run. Two rules keep that honest:
///
/// - The quality drop a manager will accept in order to rest someone is bounded
///   below. It used to be `12 × quality`, which handed the worst manager a
///   tolerance of exactly zero: since step 1 has already taken the best player
///   for the slot, no remaining deputy can match them, so rotation was
///   arithmetically impossible however exhausted the XI became. That was not a
///   gradient, it was self-harm.
/// - Below `EXHAUSTED` there is no gradient at all. A player that spent is
///   visibly unfit to start and comes out for anyone adequate.
///
/// Where judgement does bite is *which* deputy gets the shirt: the adequacy gate
/// is applied to a player's real standard, so no manager talks themselves into
/// fielding someone hopeless, but the choice between adequate options is made on
/// what the manager believes, which a poor one gets wrong.
fn ai_select_starting_xi<'a>(
    available_players: &[&'a domain::player::Player],
    formation: &str,
    quality: f64,
    seed: u64,
    load: FixtureLoad,
) -> Vec<&'a domain::player::Player> {
    /// A rotation candidate must be at least this fresh to be worth considering.
    const FRESH_FLOOR: f64 = 60.0;
    /// And meaningfully fresher than the starter it would replace.
    const MIN_FRESHNESS_GAIN: i16 = 10;
    /// Below this a player is not fit to start, whatever their manager makes of
    /// the alternatives. This is the floor the quality gradient stands on.
    const EXHAUSTED: f64 = 45.0;
    /// Quality drop a manager will accept to rest someone, worst and best. Never
    /// zero: a manager who will accept no drop can never rotate at all.
    const MIN_FIT_TOLERANCE: f64 = 6.0;
    const MAX_FIT_TOLERANCE: f64 = 12.0;
    /// On a congested run every manager rests earlier, and accepts a little more
    /// of a drop to do it — a tired first eleven asked to play twice in four days
    /// arrives spent at the second match however good it is. Manager quality
    /// still shades both: a better one rests sooner. See [`FixtureLoad`].
    const CONGESTED_REST_THRESHOLD: f64 = 90.0;
    const CONGESTED_REST_BY_QUALITY: f64 = 10.0;
    const CONGESTED_MIN_FIT_TOLERANCE: f64 = 10.0;
    /// And what any of them will accept to get an exhausted player off the pitch.
    const EXHAUSTED_FIT_TOLERANCE: f64 = 20.0;
    /// How far the worst manager can misread a player's standard, either way.
    const MAX_MISJUDGEMENT: f64 = 9.0;

    let slots = formation_slots(formation);

    // Step 1: first-choice XI by condition-free positional fit.
    // (slot index, chosen player) so the rotation step can re-evaluate per slot.
    let mut selected: Vec<(usize, &'a domain::player::Player)> =
        first_choice_eleven(available_players, formation)
            .into_iter()
            .enumerate()
            .collect();
    let mut used_ids: HashSet<String> = selected
        .iter()
        .map(|(_, player)| player.id.clone())
        .collect();

    // Step 2: load management.
    let (rest_threshold, min_tolerance) = match load {
        // 50 (poor) .. 75 (elite); tolerance 6 .. 12.
        FixtureLoad::Normal => (50.0 + 25.0 * quality, MIN_FIT_TOLERANCE),
        // 90 (poor) .. 100 (elite); tolerance 10 .. 12.
        FixtureLoad::Congested => (
            CONGESTED_REST_THRESHOLD + CONGESTED_REST_BY_QUALITY * quality,
            CONGESTED_MIN_FIT_TOLERANCE,
        ),
    };
    let fit_tolerance = min_tolerance + (MAX_FIT_TOLERANCE - min_tolerance) * quality;
    let misjudgement = MAX_MISJUDGEMENT * (1.0 - quality); // 9 (poor) .. 0 (elite)

    // What the manager believes a player is worth in this slot, which is the
    // truth only for the very best of them. Stable per player per matchday, so a
    // manager holds one opinion for the whole team sheet rather than a fresh one
    // per comparison.
    let perceived_fit = |player: &domain::player::Player, slot: &DomainPosition| {
        positional_fit_for_assignment(player, slot)
            + judgement_noise(seed, &player.id) * misjudgement
    };

    for entry in selected.iter_mut() {
        let slot = &slots[entry.0];
        let starter = entry.1;

        let condition = f64::from(starter.condition);
        if condition >= rest_threshold {
            continue; // Fresh enough — no reason to rotate.
        }
        // A spent player comes out for anyone adequate; a merely tired one only
        // for someone close to their own standard.
        let tolerance = if condition < EXHAUSTED {
            EXHAUSTED_FIT_TOLERANCE
        } else {
            fit_tolerance
        };

        let starter_fit = positional_fit_for_assignment(starter, slot);
        let starter_group = starter.position.to_group_position();
        let fresh_alternative = available_players
            .iter()
            .copied()
            .filter(|player| !used_ids.contains(&player.id))
            // Only rotate within the same position group, so load management never
            // skews the formation's distribution (e.g. fielding a 5th midfielder
            // in place of a defender, which would leave the XI a man short).
            .filter(|player| player.position.to_group_position() == starter_group)
            .filter(|player| f64::from(player.condition) >= FRESH_FLOOR)
            .filter(|player| {
                i16::from(player.condition) - i16::from(starter.condition) >= MIN_FRESHNESS_GAIN
            })
            // Adequacy is measured against what the deputy can actually do. A
            // manager may misjudge which of two capable players is better; none of
            // them mistakes a reserve-team player for a first-choice one.
            .filter(|player| positional_fit_for_assignment(player, slot) >= starter_fit - tolerance)
            // The choice between adequate options, though, is the manager's read.
            .max_by(|left, right| {
                perceived_fit(left, slot)
                    .partial_cmp(&perceived_fit(right, slot))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

        if let Some(fresh) = fresh_alternative {
            used_ids.remove(&starter.id);
            used_ids.insert(fresh.id.clone());
            entry.1 = fresh;
        }
    }

    selected.into_iter().map(|(_, player)| player).collect()
}

pub(crate) fn domain_to_engine_role(role: &domain::team::PlayerRole) -> EnginePlayerRole {
    match role {
        domain::team::PlayerRole::Standard => EnginePlayerRole::Standard,
        domain::team::PlayerRole::BallPlayingKeeper => EnginePlayerRole::BallPlayingKeeper,
        domain::team::PlayerRole::SweeperKeeper => EnginePlayerRole::SweeperKeeper,
        domain::team::PlayerRole::Stopper => EnginePlayerRole::Stopper,
        domain::team::PlayerRole::CoverCB => EnginePlayerRole::CoverCB,
        domain::team::PlayerRole::BallPlayingCB => EnginePlayerRole::BallPlayingCB,
        domain::team::PlayerRole::AttackingFB => EnginePlayerRole::AttackingFB,
        domain::team::PlayerRole::DefensiveFB => EnginePlayerRole::DefensiveFB,
        domain::team::PlayerRole::InvertedFB => EnginePlayerRole::InvertedFB,
        domain::team::PlayerRole::WingBack => EnginePlayerRole::WingBack,
        domain::team::PlayerRole::AnchorMan => EnginePlayerRole::AnchorMan,
        domain::team::PlayerRole::BallWinner => EnginePlayerRole::BallWinner,
        domain::team::PlayerRole::DeepLyingPlaymaker => EnginePlayerRole::DeepLyingPlaymaker,
        domain::team::PlayerRole::BoxToBox => EnginePlayerRole::BoxToBox,
        domain::team::PlayerRole::Carrilero => EnginePlayerRole::Carrilero,
        domain::team::PlayerRole::Mezzala => EnginePlayerRole::Mezzala,
        domain::team::PlayerRole::AdvancedPlaymaker => EnginePlayerRole::AdvancedPlaymaker,
        domain::team::PlayerRole::ShadowStriker => EnginePlayerRole::ShadowStriker,
        domain::team::PlayerRole::WideForward => EnginePlayerRole::WideForward,
        domain::team::PlayerRole::InsideForward => EnginePlayerRole::InsideForward,
        domain::team::PlayerRole::InvertedWinger => EnginePlayerRole::InvertedWinger,
        domain::team::PlayerRole::Poacher => EnginePlayerRole::Poacher,
        domain::team::PlayerRole::TargetMan => EnginePlayerRole::TargetMan,
        domain::team::PlayerRole::DeepLyingForward => EnginePlayerRole::DeepLyingForward,
        domain::team::PlayerRole::False9 => EnginePlayerRole::False9,
        domain::team::PlayerRole::PressingForward => EnginePlayerRole::PressingForward,
        domain::team::PlayerRole::CompleteForward => EnginePlayerRole::CompleteForward,
    }
}

pub(crate) fn domain_to_engine_tactics(t: &domain::team::TacticsPhaseSettings) -> TacticsConfig {
    TacticsConfig {
        pressing_intensity: match t.pressing_intensity {
            domain::team::PressingIntensity::Passive => PressingIntensity::Passive,
            domain::team::PressingIntensity::Medium => PressingIntensity::Medium,
            domain::team::PressingIntensity::Aggressive => PressingIntensity::Aggressive,
        },
        defensive_line: match t.defensive_line {
            domain::team::DefensiveLine::VeryLow => DefensiveLine::VeryLow,
            domain::team::DefensiveLine::Low => DefensiveLine::Low,
            domain::team::DefensiveLine::Medium => DefensiveLine::Medium,
            domain::team::DefensiveLine::High => DefensiveLine::High,
        },
        width: match t.width {
            domain::team::PitchWidth::Narrow => TacticsPitchWidth::Narrow,
            domain::team::PitchWidth::Normal => TacticsPitchWidth::Normal,
            domain::team::PitchWidth::Wide => TacticsPitchWidth::Wide,
        },
        build_up_style: match t.build_up_style {
            domain::team::BuildUpStyle::Short => TacticsBuildUpStyle::Short,
            domain::team::BuildUpStyle::Mixed => TacticsBuildUpStyle::Mixed,
            domain::team::BuildUpStyle::Long => TacticsBuildUpStyle::Long,
        },
        marking_style: match t.marking_style {
            domain::team::MarkingStyle::Zonal => MarkingStyle::Zonal,
            domain::team::MarkingStyle::Mixed => MarkingStyle::Mixed,
            domain::team::MarkingStyle::ManToMan => MarkingStyle::ManToMan,
        },
        tempo: match t.tempo {
            domain::team::Tempo::Patient => Tempo::Patient,
            domain::team::Tempo::Direct => Tempo::Direct,
        },
        defensive_shape: match t.defensive_shape {
            domain::team::DefensiveShape::Stretched => DefensiveShape::Stretched,
            domain::team::DefensiveShape::Normal => DefensiveShape::Normal,
            domain::team::DefensiveShape::Compact => DefensiveShape::Compact,
        },
        counter_press_duration: match t.counter_press_duration {
            domain::team::CounterPressDuration::None => CounterPressDuration::None,
            domain::team::CounterPressDuration::Short => CounterPressDuration::Short,
            domain::team::CounterPressDuration::Long => CounterPressDuration::Long,
        },
        break_speed: match t.break_speed {
            domain::team::BreakSpeed::Slow => BreakSpeed::Slow,
            domain::team::BreakSpeed::Medium => BreakSpeed::Medium,
            domain::team::BreakSpeed::Fast => BreakSpeed::Fast,
        },
    }
}

/// What the fitness table's multiplier averages over the fouls of a club season, so that dividing
/// by it keeps the season's club-match injuries where they were and only their spread follows
/// fitness.
///
/// Measured on the shipped world, one season with every competition played, on 1 Jan 2027: 23,515
/// engine injury events with the raw table against 21,768 without it, over seeds 1 to 4 (1.0726 to
/// 1.0982 apart). It was 1.1384 while only the fouled player could be hurt. Since anyone on the
/// pitch can (#1843), it is closer to the table's average over squads' days (about 1.06).
///
/// It is calibrated against today's fitness distribution (91% of club players' days at fitness 70
/// to 89), so measure it again with `season-harness --test measure_club_injuries`, whose header
/// gives the procedure, if the table, the engine's injury probability, or anything that moves
/// players' fitness (training, condition, recovery) changes.
const CLUB_MATCH_MEAN_INJURY_MULTIPLIER: f64 = 1.0803;

fn admitted_engine_roles(position: &DomainPosition) -> impl Iterator<Item = EnginePlayerRole> + '_ {
    position.valid_roles().iter().map(domain_to_engine_role)
}

/// Check an engine role against the domain position at the bridge.
pub(crate) fn slot_admits_engine_role(position: &DomainPosition, role: EnginePlayerRole) -> bool {
    admitted_engine_roles(position).any(|candidate| candidate == role)
}

/// When a short-handed lineup no longer matches a granular slot's line, use the simulated
/// line's domain position rather than admitting roles for a line the player does not occupy.
pub(crate) fn slot_at_simulated_line(slot: &DomainPosition, line: Position) -> DomainPosition {
    if engine_line(slot) == line {
        return slot.clone();
    }
    match line {
        Position::Goalkeeper => DomainPosition::Goalkeeper,
        Position::Defender => DomainPosition::Defender,
        Position::Midfielder => DomainPosition::Midfielder,
        Position::Forward => DomainPosition::Forward,
    }
}

/// The roles each slot admits, given the line each starter plays in: `slots` is the side's own
/// (`team_slots_for`), so a slot the manager moved admits what its new position admits.
pub(crate) fn admitted_roles_for_slots(
    slots: &[DomainPosition],
    lines: &[Position],
) -> Vec<Vec<EnginePlayerRole>> {
    slots
        .iter()
        .zip(lines)
        .map(|(slot, line)| admitted_engine_roles(&slot_at_simulated_line(slot, *line)).collect())
        .collect()
}

/// The engine line a position plays in.
pub(crate) fn engine_line(position: &DomainPosition) -> Position {
    match position.to_group_position() {
        DomainPosition::Goalkeeper => Position::Goalkeeper,
        DomainPosition::Defender => Position::Defender,
        DomainPosition::Midfielder => Position::Midfielder,
        DomainPosition::Forward => Position::Forward,
        _ => Position::Midfielder,
    }
}

fn to_engine_player(
    p: &domain::player::Player,
    role: EnginePlayerRole,
    deployed: Option<&DomainPosition>,
) -> PlayerData {
    // Fall back to the player's natural position (not `p.position`, which on
    // legacy saves can still hold a stale coarse bucket written by the old
    // set_formation stat-ranking).
    let pos = engine_line(deployed.unwrap_or(&p.natural_position));

    PlayerData {
        id: p.id.clone(),
        name: p.match_name.clone(),
        position: pos,
        ovr: p.ovr,
        condition: p.condition,
        fitness: p.fitness,
        // Match fitness as it stands before the match: its wear is applied afterwards.
        injury_risk: crate::player_wear::injury_multiplier_from_fitness(p.fitness)
            / CLUB_MATCH_MEAN_INJURY_MULTIPLIER,
        line_familiarity: familiarity::line_familiarity(p, deployed),
        // His mood as it stands at kick-off; the half-time talk refits it (`LiveMatchSession::refit_morale`).
        morale_factor: morale::morale_factor(p.morale),
        pace: p.attributes.pace,
        stamina: p.attributes.stamina,
        strength: p.attributes.strength,
        agility: p.attributes.agility,
        passing: p.attributes.passing,
        shooting: p.attributes.shooting,
        tackling: p.attributes.tackling,
        dribbling: p.attributes.dribbling,
        defending: p.attributes.defending,
        positioning: p.attributes.positioning,
        vision: p.attributes.vision,
        decisions: p.attributes.decisions,
        composure: p.attributes.composure,
        aggression: p.attributes.aggression,
        teamwork: p.attributes.teamwork,
        leadership: p.attributes.leadership,
        handling: p.attributes.handling,
        reflexes: p.attributes.reflexes,
        aerial: p.attributes.aerial,
        traits: p.traits.iter().map(|t| format!("{:?}", t)).collect(),
        role,
    }
}

/// Auto-select set-piece takers from a set of player IDs.
/// Returns (captain_id, penalty_taker_id, free_kick_taker_id, corner_taker_id).
pub fn auto_select_set_pieces(
    game: &Game,
    player_ids: &[String],
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let players: Vec<&domain::player::Player> = player_ids
        .iter()
        .filter_map(|id| game.players.iter().find(|p| &p.id == id))
        .collect();
    set_piece_takers_among(&players)
}

/// The set-piece takers among `players`, who are the eleven on the pitch.
pub(crate) fn set_piece_takers_among(
    players: &[&domain::player::Player],
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    if players.is_empty() {
        return (None, None, None, None);
    }

    // Captain: highest leadership + teamwork
    let captain = players
        .iter()
        .max_by_key(|p| (p.attributes.leadership as u16) + (p.attributes.teamwork as u16))
        .map(|p| p.id.clone());

    // Penalty taker: highest shooting + composure (exclude GK)
    let penalty = players
        .iter()
        .filter(|p| p.position != DomainPosition::Goalkeeper)
        .max_by_key(|p| (p.attributes.shooting as u16) + (p.attributes.composure as u16))
        .map(|p| p.id.clone());

    // Free kick taker: highest passing + vision + shooting (exclude GK)
    let free_kick = players
        .iter()
        .filter(|p| p.position != DomainPosition::Goalkeeper)
        .max_by_key(|p| {
            (p.attributes.passing as u16)
                + (p.attributes.vision as u16)
                + (p.attributes.shooting as u16) / 2
        })
        .map(|p| p.id.clone());

    // Corner taker: highest passing + vision (exclude GK, prefer different from FK)
    let corner = players
        .iter()
        .filter(|p| p.position != DomainPosition::Goalkeeper)
        .max_by_key(|p| {
            let base = (p.attributes.passing as u16) + (p.attributes.vision as u16);
            // Small penalty if same as free kick taker to encourage variety
            if free_kick.as_ref() == Some(&p.id) {
                base.saturating_sub(5)
            } else {
                base
            }
        })
        .map(|p| p.id.clone());

    (captain, penalty, free_kick, corner)
}

mod familiarity;
mod morale;
pub(crate) use familiarity::{line_familiarity, slot_factor};
pub(crate) use morale::morale_factor;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod match_day_pool_tests {
    use super::tests::{attrs, club_whose_only_keeper_is_injured, mk, mk_pos};
    use super::*;
    use domain::player::Position as DomainPos;
    pub(crate) fn match_day_game(is_user: bool, seniors: usize, youth: usize) -> Game {
        use domain::player::SquadRole;
        let mut game = club_whose_only_keeper_is_injured(is_user);
        game.players.clear();
        for i in 0..seniors {
            let position = if i == 0 {
                DomainPos::Goalkeeper
            } else {
                DomainPos::CenterBack
            };
            let mut player = mk_pos(&format!("senior-{i:02}"), position, 60, 100);
            player.team_id = Some("club".into());
            game.players.push(player);
        }
        for i in 0..youth {
            let mut player = mk(&format!("youth-{i:02}"), 80 + i as u8, 100);
            player.team_id = Some("club".into());
            player.squad_role = SquadRole::Youth;
            game.players.push(player);
        }
        game
    }

    fn match_day_ids(game: &Game) -> HashSet<String> {
        let (team, bench) = build_team_with_bench(game, "club");
        team.players
            .into_iter()
            .chain(bench)
            .map(|p| p.id)
            .collect()
    }

    /// Given enough healthy seniors, when either manager builds a match-day squad,
    /// then youth are excluded and all seniors remain eligible, even above eighteen.
    #[test]
    fn a_full_senior_match_day_pool_excludes_youth_for_ai_and_user() {
        for is_user in [false, true] {
            for seniors in [18, 22] {
                let game = match_day_game(is_user, seniors, 4);
                let ids = match_day_ids(&game);
                assert_eq!(ids.len(), seniors);
                assert!(ids.iter().all(|id| id.starts_with("senior-")));
            }
        }
    }

    /// Given seventeen healthy seniors and several youth, when either manager builds
    /// the squad, then only the strongest youth tops it up to eighteen.
    #[test]
    fn one_youth_tops_up_seventeen_seniors_for_ai_and_user() {
        for is_user in [false, true] {
            let game = match_day_game(is_user, 17, 4);
            let ids = match_day_ids(&game);
            assert_eq!(ids.len(), 18);
            assert!(ids.contains("youth-03"));
            assert_eq!(ids.iter().filter(|id| id.starts_with("youth-")).count(), 1);
        }
    }

    /// Given injured seniors and youth and a player from another club, when either
    /// manager builds the squad, then only this club's healthy players fill the gap.
    #[test]
    fn injuries_and_other_clubs_do_not_count_towards_the_healthy_pool() {
        use domain::player::Injury;
        for is_user in [false, true] {
            let mut game = match_day_game(is_user, 18, 5);
            for id in ["senior-16", "senior-17", "youth-04"] {
                game.players.iter_mut().find(|p| p.id == id).unwrap().injury = Some(Injury {
                    name: "common.injuries.calfStrain".into(),
                    days_remaining: 3,
                });
            }
            game.players
                .iter_mut()
                .find(|p| p.id == "youth-03")
                .unwrap()
                .team_id = Some("other".into());
            let ids = match_day_ids(&game);
            assert_eq!(ids.len(), 18);
            assert!(ids.contains("youth-02") && ids.contains("youth-01"));
            assert!(!ids.contains("youth-00"));
            for id in ["senior-16", "senior-17", "youth-04", "youth-03"] {
                assert!(!ids.contains(id));
            }
        }
    }

    /// Given a saved XI containing a youth player and eighteen healthy seniors, when
    /// the user builds the squad, then the saved XI cannot bypass the senior pool.
    #[test]
    fn a_saved_youth_starter_cannot_bypass_a_full_senior_pool() {
        let mut game = match_day_game(true, 18, 1);
        game.teams[0].starting_xi_ids = (0..10)
            .map(|i| format!("senior-{i:02}"))
            .chain(std::iter::once("youth-00".into()))
            .collect();
        game.league = Some(domain::league::League {
            fixtures: vec![domain::league::Fixture {
                home_team_id: "club".into(),
                away_team_id: "club".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        // The public kickoff preparation must reconcile what the next save stores.
        crate::live_match_manager::prepare_kick_off(&mut game, 0, None);
        let (team, bench) = build_team_with_bench(&game, "club");
        let starters: Vec<String> = team.players.iter().map(|p| p.id.clone()).collect();
        assert_eq!(starters.len(), 11);
        assert_eq!(starters.iter().collect::<HashSet<_>>().len(), 11);
        assert_eq!(
            &starters[..10],
            &(0..10)
                .map(|i| format!("senior-{i:02}"))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            starters[10], "senior-17",
            "the best remaining senior replaces the youth in his slot"
        );
        assert!(
            !starters
                .iter()
                .chain(bench.iter().map(|p| &p.id))
                .any(|id| id == "youth-00")
        );
        let loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        assert_eq!(loaded.teams[0].starting_xi_ids, starters);
    }

    /// Given an AI club that signs free agents at kick-off, When the kick-off is prepared with
    /// the matchday's lookups, Then the same players are signed as without them and the lookups
    /// find the club's new players afterwards.
    #[test]
    fn a_kick_off_prepared_with_lookups_signs_as_without_and_the_lookups_follow() {
        use crate::turn::matchday_lookups::MatchdayLookups;
        let mut game = match_day_game(false, 18, 0);
        // One keeper short, and no midfielders or forwards at all.
        for (index, position) in [
            DomainPos::Goalkeeper,
            DomainPos::CentralMidfielder,
            DomainPos::CentralMidfielder,
            DomainPos::CentralMidfielder,
            DomainPos::CentralMidfielder,
            DomainPos::Striker,
            DomainPos::Striker,
        ]
        .into_iter()
        .enumerate()
        {
            let mut agent = mk_pos(&format!("agent-{index}"), position, 60, 100);
            agent.team_id = None;
            game.players.push(agent);
        }
        game.league = Some(domain::league::League {
            fixtures: vec![domain::league::Fixture {
                home_team_id: "club".into(),
                away_team_id: "ghost".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut without = game.clone();
        let mut with = game;
        let mut lookups = MatchdayLookups::of(&with);

        crate::live_match_manager::prepare_kick_off(&mut without, 0, None);
        crate::live_match_manager::prepare_kick_off(&mut with, 0, Some(&mut lookups));

        let teams = |game: &Game| -> Vec<Option<String>> {
            game.players.iter().map(|p| p.team_id.clone()).collect()
        };
        assert_eq!(teams(&with), teams(&without));
        assert!(
            teams(&with)
                .iter()
                .filter(|t| t.as_deref() == Some("club"))
                .count()
                > 18,
            "the club signed nobody, so this proves nothing"
        );
        assert_eq!(
            lookups.club(&with, "club"),
            crate::match_day_eligibility::club_positions(&with.players, "club")
        );
    }

    /// Given a saved XI whose senior starter is injured on match day
    /// When the kick-off is prepared
    /// Then his id is still saved in his slot: a one-match replacement is not the lineup
    #[test]
    fn an_injured_saved_senior_keeps_his_slot_in_the_saved_xi() {
        let mut game = match_day_game(true, 18, 0);
        let saved: Vec<String> = (0..11).map(|i| format!("senior-{i:02}")).collect();
        game.teams[0].starting_xi_ids = saved.clone();
        game.players
            .iter_mut()
            .find(|p| p.id == "senior-03")
            .unwrap()
            .injury = Some(domain::player::Injury {
            name: "Knock".into(),
            days_remaining: 3,
        });
        game.league = Some(domain::league::League {
            fixtures: vec![domain::league::Fixture {
                home_team_id: "club".into(),
                away_team_id: "club".into(),
                ..Default::default()
            }],
            ..Default::default()
        });

        crate::live_match_manager::prepare_kick_off(&mut game, 0, None);

        assert_eq!(game.teams[0].starting_xi_ids, saved);
    }

    /// Given fewer players than a full squad needs, when either manager builds it,
    /// then all available youth are used without promotion or fabricated players.
    #[test]
    fn a_thin_pool_uses_available_youth_without_promoting_them() {
        use domain::player::SquadRole;
        for is_user in [false, true] {
            let game = match_day_game(is_user, 10, 2);
            let ids = match_day_ids(&game);
            assert_eq!(ids.len(), 12);
            assert!(ids.contains("youth-00") && ids.contains("youth-01"));
            assert!(
                game.players
                    .iter()
                    .filter(|p| p.id.starts_with("youth-"))
                    .all(|p| p.squad_role == SquadRole::Youth)
            );
        }
    }

    /// Given equally rated youth and a one-player shortage, when the game is saved,
    /// loaded and its youth reordered, then the same bounded pool is chosen.
    #[test]
    fn youth_top_up_is_stable_after_save_load_and_candidate_reordering() {
        for is_user in [false, true] {
            let mut game = match_day_game(is_user, 17, 4);
            for p in game
                .players
                .iter_mut()
                .filter(|p| p.id.starts_with("youth-"))
            {
                p.attributes = attrs(90);
            }
            let ids = match_day_ids(&game);
            assert_eq!(ids.len(), 18);
            assert!(ids.contains("youth-00"));
            let mut loaded: Game =
                serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
            loaded.players[17..].reverse();
            assert_eq!(match_day_ids(&loaded), ids);
            assert!(
                loaded
                    .players
                    .iter()
                    .filter(|p| p.id.starts_with("youth-"))
                    .all(|p| p.squad_role == domain::player::SquadRole::Youth)
            );
        }
    }
    fn keeper_crisis(is_user: bool, seniors: usize) -> Game {
        let mut game = match_day_game(is_user, seniors + 2, 3);
        for i in 0..2 {
            let p = &mut game.players[i];
            p.position = DomainPos::Goalkeeper;
            p.natural_position = DomainPos::Goalkeeper;
            p.injury = Some(domain::player::Injury {
                name: "knock".into(),
                days_remaining: 5,
            });
        }
        let keeper = game
            .players
            .iter_mut()
            .find(|p| p.id == "youth-00")
            .unwrap();
        keeper.position = DomainPos::Goalkeeper;
        keeper.natural_position = DomainPos::Goalkeeper;
        keeper.attributes = attrs(40);
        game
    }

    /// Given injured senior keepers and a youth keeper below the numeric cut,
    /// when the AI builds its squad, then the healthy youth keeper starts in goal.
    #[test]
    fn the_ai_calls_up_a_keeper_before_applying_the_pool_cap() {
        for seniors in [17, 18, 22] {
            let game = keeper_crisis(false, seniors);
            let (team, bench) = build_team_with_bench(&game, "club");
            assert_eq!(team.players[0].id, "youth-00");
            assert_eq!(team.players.len(), 11);
            assert_eq!(team.players.len() + bench.len(), seniors.max(17) + 1);
            assert!(!match_day_ids(&game).contains("youth-02"));
        }
    }

    /// Given injured senior keepers and a saved injured keeper, when the user
    /// builds the squad, then the healthy youth keeper replaces him at slot zero.
    #[test]
    fn the_user_calls_up_a_keeper_before_applying_the_pool_cap() {
        for seniors in [17, 18, 22] {
            let mut game = keeper_crisis(true, seniors);
            game.teams[0].starting_xi_ids = (0..11).map(|i| format!("senior-{i:02}")).collect();
            let (team, bench) = build_team_with_bench(&game, "club");
            assert_eq!(team.players[0].id, "youth-00");
            assert_eq!(team.players.len(), 11);
            assert_eq!(team.players.len() + bench.len(), seniors.max(17) + 1);
        }
    }

    /// Given no saved XI and injured senior keepers, when the user auto-selects,
    /// then the weak called-up keeper starts ahead of higher-rated outfielders.
    #[test]
    fn the_user_auto_selects_the_called_up_keeper_without_a_saved_eleven() {
        let mut game = keeper_crisis(true, 18);
        game.teams[0].starting_xi_ids.clear();
        let (side, _) = build_team_with_bench(&game, "club");
        assert_eq!(side.players.len(), 11);
        assert_eq!(side.players[0].id, "youth-00");
    }

    /// Given ten healthy players including a weak youth keeper and an injured
    /// outfielder, when either manager tops up the XI, then reseating keeps him in goal.
    #[test]
    fn treatment_room_reseating_keeps_the_called_up_keeper_in_goal() {
        for is_user in [false, true] {
            let mut game = match_day_game(is_user, 10, 1);
            let injured = &mut game.players[0];
            injured.position = DomainPos::CenterBack;
            injured.natural_position = DomainPos::CenterBack;
            injured.attributes = attrs(99);
            injured.injury = Some(domain::player::Injury {
                name: "knock".into(),
                days_remaining: 5,
            });
            let keeper = game.players.last_mut().unwrap();
            keeper.position = DomainPos::Goalkeeper;
            keeper.natural_position = DomainPos::Goalkeeper;
            keeper.attributes = attrs(40);
            let (side, _) = build_team_with_bench(&game, "club");
            assert_eq!(side.players.len(), 11);
            assert!(side.players.iter().any(|p| p.id == "senior-00"));
            assert_eq!(side.players[0].id, "youth-00");
        }
    }
}
