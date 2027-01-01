//! The manager on the touchline.
//!
//! Consulted once a minute for every side the player is not managing. What
//! follows is a model of when a manager looks up from the game and what he does
//! about what he sees — not a search, not a policy learned from anything.
//!
//! # Checkpoints, not a lottery
//!
//! This used to be a per-minute dice roll: about a 1% chance a minute of
//! noticing anything at all, scaled by experience. Two goals down with fifteen
//! minutes left, that is roughly a one-in-four chance of the manager ever
//! reacting — and when he did react, the minute he reacted in was noise. It is
//! also why the answer to "why did that side never make a substitution?" was
//! always "it rolled badly", which is not an answer a supporter accepts.
//!
//! A manager here looks up at a few well-known moments — the interval, the hour,
//! seventy, eighty — and immediately when something happens that will not wait.
//! What he decides at those moments is then a function of the match rather than
//! of the roll. Randomness is left in exactly one place: which of two players
//! who are equally spent comes off, where a less experienced manager takes the
//! wrong one off more often. It never decides *whether* he acts.
//!
//! # Why this cannot oscillate
//!
//! Nothing here ever issues a command to undo an earlier one. A target is only
//! produced by a position that calls for it, and a position that has stopped
//! calling for it produces no target rather than the opposite one — so a side
//! that dropped deep under pressure stays deep when the pressure lifts instead
//! of flapping between shapes every time it takes stock. That is the hysteresis,
//! and it is a property of the shape of the code rather than a timer.

use rand::{Rng, RngExt};

use crate::live_match::{AiObservation, LiveMatchState, MatchCommand, MatchPhase};
use crate::shared::condition_factor;
use crate::types::{
    BreakSpeed, CounterPressDuration, DefensiveLine, DefensiveShape, PlayStyle, PlayerData,
    PlayerRole, Position, PressingIntensity, Side, TacticalDial, TacticsConfig, TacticsPitchWidth,
};

// ---------------------------------------------------------------------------
// AiPersonality — determines decision-making style
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AiPersonality {
    /// Safe play: works to the scheduled checkpoints and changes the personnel.
    Pragmatist,
    /// Bold: reaches for a different shape before a different label, and looks
    /// up the moment a goal goes against him.
    Visionary,
    /// Reactive: takes stock every time the score changes, either way round.
    Reactive,
}

// ---------------------------------------------------------------------------
// AI Manager profile — drives decision-making style
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AiProfile {
    /// The caller uses club reputation to set experience and personality.
    /// Match decisions do not read this field directly.
    pub reputation: u32,
    /// More experience (0 to 100) adds earlier checks, lowers the condition
    /// threshold from minute 60 and reduces mistakes when fatigue levels are close.
    pub experience: u8,
    /// Which goals prompt a review and whether to try a bolder formation
    /// before changing play style when behind.
    pub personality: AiPersonality,
}

impl Default for AiProfile {
    fn default() -> Self {
        Self {
            reputation: 500,
            experience: 50,
            personality: AiPersonality::Pragmatist,
        }
    }
}

// ---------------------------------------------------------------------------
// When a manager looks up
// ---------------------------------------------------------------------------

/// The hour, and the two windows either side of it, are when substitutions get
/// made in a football match. An experienced manager works to all three; one who
/// has seen less waits longer before admitting the game is getting away.
///
/// Every manager keeps the eighty-minute look. Below that there is a position
/// nobody disagrees about, and a manager who could not see it would be a bug
/// rather than a character.
fn checkpoints(experience: u8) -> &'static [u8] {
    match experience {
        0..=39 => &[80],
        40..=69 => &[70, 80],
        _ => &[60, 70, 80],
    }
}

/// The last look before penalties. The interval in extra time is covered by the
/// phase itself, the same way half-time is.
const LAST_CHANCE: u8 = 113;

/// Is this a moment the manager is paying attention?
pub(crate) fn takes_stock(obs: &AiObservation<'_>, profile: &AiProfile) -> bool {
    // The interval. Every manager gets one, whatever his experience: it is the
    // one moment in a football match when nobody is playing and everybody is
    // listening. The AI used to sit both of them out entirely, because
    // `HalfTime` is a phase of its own and the phase gate only admitted play.
    if matches!(
        obs.phase,
        MatchPhase::HalfTime | MatchPhase::ExtraTimeHalfTime
    ) {
        return true;
    }

    // A sending-off rewrites the match for both sides and waits for nothing.
    if obs.dismissal_this_minute {
        return true;
    }

    // So does an injury nobody can come on for: the side plays on a player short.
    if obs.injured_off_this_minute && !obs.can_substitute() {
        return true;
    }

    // A goal is news to some managers and only confirmation to others.
    if obs.goal_this_minute && reacts_to_the_score(profile, obs) {
        return true;
    }

    checkpoints(profile.experience).contains(&obs.minute) || obs.minute == LAST_CHANCE
}

fn reacts_to_the_score(profile: &AiProfile, obs: &AiObservation<'_>) -> bool {
    match profile.personality {
        AiPersonality::Reactive => true,
        // Bold, not twitchy: he looks up when one has gone against him — a
        // goal his side conceded, not merely any goal while behind (pulling one
        // back to 1-2 is not one going against him).
        AiPersonality::Visionary => obs.conceded_this_minute,
        // Waits for the interval or the hour, and is usually right to.
        AiPersonality::Pragmatist => false,
    }
}

// ---------------------------------------------------------------------------
// AI decision engine — called once per minute for AI-controlled sides
// ---------------------------------------------------------------------------

/// Evaluate the current match state and return any commands the AI wants to
/// execute. Should be called after each `step_minute` for AI-controlled sides.
pub fn ai_decide<R: Rng>(
    match_state: &LiveMatchState,
    side: Side,
    profile: &AiProfile,
    rng: &mut R,
) -> Vec<MatchCommand> {
    let mut commands = Vec::new();

    // One borrowed view for the whole decision. This used to be three
    // `MatchSnapshot`s — see `live_match::observation` for what that cost.
    let obs = match_state.observe(side);

    // No substitute may come on once extra time is over, but a shootout needs somebody in goal.
    let shootout_next = obs.phase == MatchPhase::ExtraTimeEnd && obs.goal_diff == 0;
    if shootout_next || obs.phase == MatchPhase::PenaltyShootout {
        return match_state.order_a_stand_in(side).into_iter().collect();
    }

    // The manager is present while the match is being played and while it is
    // paused for an interval; not before the kick-off, and not once it is over. Between full time
    // and extra time he only fills an empty goal, without which extra time cannot begin.
    match obs.phase {
        MatchPhase::FirstHalf
        | MatchPhase::SecondHalf
        | MatchPhase::ExtraTimeFirstHalf
        | MatchPhase::ExtraTimeSecondHalf
        | MatchPhase::HalfTime
        | MatchPhase::ExtraTimeHalfTime => {}
        MatchPhase::FullTime if match_state.needs_a_keeper(side) => {
            return put_somebody_in_goal(match_state, &obs, profile, rng)
                .into_iter()
                .collect();
        }
        _ => return commands,
    }

    let taking_stock = takes_stock(&obs, profile);

    // No goalkeeper in goal is not a decision, it is an emergency, and it does not wait for a
    // checkpoint or for anything else he might do with a substitution. An outfielder is ordered in
    // only when nobody is there.
    let for_the_goal = if obs.goalkeeper_in_goal {
        None
    } else {
        put_somebody_in_goal(match_state, &obs, profile, rng)
    };
    if for_the_goal.is_some() {
        commands.extend(for_the_goal);
    } else if obs.subs_made < obs.max_subs
        && let Some(sub_cmd) = consider_substitution(&obs, profile, taking_stock, rng)
    {
        commands.push(sub_cmd);
    }

    if taking_stock && let Some(tactic_cmd) = consider_tactic_change(&obs, profile) {
        commands.push(tactic_cmd);
    }

    commands
}

// ---------------------------------------------------------------------------
// Substitution logic
// ---------------------------------------------------------------------------

/// One goal down is a position; two goals down is a problem. The first is worth
/// changing something for once the hour has gone, the second at any point a
/// manager looks up, the interval included.
const CHASE_ONE_GOAL_FROM: u8 = 60;
/// A lead is worth protecting once there is little enough left of the match for
/// protecting it to be the whole job.
const SEE_OUT_A_LEAD_FROM: u8 = 80;
/// However badly the game is going, somebody has to hold the line together.
const A_BACK_LINE_WORTH_KEEPING: usize = 3;
/// However well it is going, somebody has to chase the clearances.
const A_FORWARD_TO_CHASE_CLEARANCES: usize = 1;
/// Two players this close in condition are, to the eye, the same player. Inside
/// the gap a manager can be wrong about which of them to take off.
const TOO_CLOSE_TO_CALL: f64 = 10.0;

fn consider_substitution<R: Rng>(
    obs: &AiObservation<'_>,
    profile: &AiProfile,
    taking_stock: bool,
    rng: &mut R,
) -> Option<MatchCommand> {
    if obs.bench.is_empty() {
        return None;
    }

    // A player off injured is a gap until somebody comes on for him.
    if let Some(cmd) = replace_the_injured(obs) {
        return Some(cmd);
    }

    // Exhaustion is not a judgement call, and this branch has never been behind
    // a dice roll. Holding it back to a checkpoint would make the AI react to a
    // spent player *later* than it does today, and the condition economy was
    // measured with it firing the minute a starter crosses the line.
    if let Some(cmd) = replace_the_exhausted(obs, profile) {
        return Some(cmd);
    }

    if !taking_stock {
        return None;
    }

    if chasing(obs) {
        return chase_the_game(obs, profile, rng);
    }
    if obs.goal_diff > 0 && obs.minute >= SEE_OUT_A_LEAD_FROM {
        return protect_the_lead(obs, profile, rng);
    }

    None
}

/// Is this side behind in a way that calls for something to be done?
fn chasing(obs: &AiObservation<'_>) -> bool {
    obs.goal_diff <= -2 || (obs.goal_diff == -1 && obs.minute >= CHASE_ONE_GOAL_FROM)
}

/// The reserve keeper if he can come on, otherwise an outfielder when nobody is in goal.
fn put_somebody_in_goal<R: Rng>(
    match_state: &LiveMatchState,
    obs: &AiObservation<'_>,
    profile: &AiProfile,
    rng: &mut R,
) -> Option<MatchCommand> {
    bring_on_a_keeper(obs, profile, rng).or_else(|| match_state.order_a_stand_in(obs.side))
}

/// There is no goalkeeper in goal: the reserve comes on, while the side can still make
/// a substitution and has one on the bench.
///
/// Whoever is already off injured makes way first, the keeper before anyone: it costs the side
/// nobody. Otherwise who makes way is the same question as anywhere else, asked of a shorter
/// list: a side down to ten and without a keeper is not taking a defender off. An outfielder standing in
/// goal goes back to the place he left, so he is not the one.
fn bring_on_a_keeper<R: Rng>(
    obs: &AiObservation<'_>,
    profile: &AiProfile,
    rng: &mut R,
) -> Option<MatchCommand> {
    if !obs.can_substitute() {
        return None;
    }

    // `find_best_bench_replacement` falls back to the best player of any
    // position, which is the right answer everywhere else and useless here.
    let keeper_on = find_best_bench_replacement(
        obs.bench,
        Position::Goalkeeper,
        Position::Goalkeeper,
        obs,
        None,
    )?;
    if keeper_on.position != Position::Goalkeeper {
        return None;
    }

    let already_off = obs
        .injured_and_not_replaced()
        .min_by_key(|p| p.position != Position::Goalkeeper);
    let makes_way = already_off.or_else(|| {
        [Position::Forward, Position::Midfielder, Position::Defender]
            .into_iter()
            .find_map(|position| {
                let candidates: Vec<&PlayerData> = obs
                    .team
                    .players
                    .iter()
                    .filter(|p| p.position == position && obs.available(p))
                    .collect();
                least_missed(&candidates, obs, profile, rng)
            })
    })?;

    Some(MatchCommand::Substitute {
        side: obs.side,
        player_off_id: makes_way.id.clone(),
        player_on_id: keeper_on.id.clone(),
    })
}

/// Bring on the best player for the line a player off injured left.
fn replace_the_injured(obs: &AiObservation<'_>) -> Option<MatchCommand> {
    let injured = obs.injured_and_not_replaced().next()?;
    let replacement =
        find_best_bench_replacement(obs.bench, injured.position, injured.position, obs, None)?;
    Some(MatchCommand::Substitute {
        side: obs.side,
        player_off_id: injured.id.clone(),
        player_on_id: replacement.id.clone(),
    })
}

/// Take off whoever has least left to give, and replace him in kind.
fn replace_the_exhausted(obs: &AiObservation<'_>, profile: &AiProfile) -> Option<MatchCommand> {
    let experience_factor = profile.experience as f64 / 100.0;

    let fatigue_threshold = if obs.minute >= 75 {
        55.0 - experience_factor * 10.0
    } else if obs.minute >= 60 {
        45.0 - experience_factor * 8.0
    } else {
        35.0 // only for very tired players before 60'
    };

    let mut worst: Option<(&PlayerData, f64)> = None;
    for p in &obs.team.players {
        if p.position == Position::Goalkeeper {
            continue; // Don't sub the goalkeeper for fatigue
        }
        if !obs.available(p) {
            continue;
        }
        let condition = obs.condition_of(p);
        if condition >= fatigue_threshold {
            continue;
        }
        match worst {
            None => worst = Some((p, condition)),
            Some((_, worst_condition)) if condition < worst_condition => {
                worst = Some((p, condition));
            }
            Some(_) => {}
        }
    }

    let (tired_player, _) = worst?;
    let replacement = find_best_bench_replacement(
        obs.bench,
        tired_player.position,
        tired_player.position,
        obs,
        None,
    )?;
    Some(MatchCommand::Substitute {
        side: obs.side,
        player_off_id: tired_player.id.clone(),
        player_on_id: replacement.id.clone(),
    })
}

/// Behind: a forward for someone further back, without dismantling the defence.
fn chase_the_game<R: Rng>(
    obs: &AiObservation<'_>,
    profile: &AiProfile,
    rng: &mut R,
) -> Option<MatchCommand> {
    let defenders = obs
        .team
        .players
        .iter()
        .filter(|p| p.position == Position::Defender && obs.available(p))
        .count();

    let candidates: Vec<&PlayerData> = obs
        .team
        .players
        .iter()
        .filter(|p| obs.available(p))
        .filter(|p| match p.position {
            Position::Defender => defenders > A_BACK_LINE_WORTH_KEEPING,
            Position::Midfielder => true,
            _ => false,
        })
        .collect();

    let player_off = least_missed(&candidates, obs, profile, rng)?;

    let preferred_role = preferred_attacking_substitute_role(obs.team.play_style);
    let attacker_on = find_best_bench_replacement(
        obs.bench,
        Position::Forward,
        player_off.position,
        obs,
        preferred_role,
    )?;

    Some(MatchCommand::Substitute {
        side: obs.side,
        player_off_id: player_off.id.clone(),
        player_on_id: attacker_on.id.clone(),
    })
}

/// The role a side of each style wants in the forward it brings on: a side that presses wants a
/// forward who presses.
const ATTACKING_SUBSTITUTE_ROLES: [(PlayStyle, PlayerRole); 1] =
    [(PlayStyle::HighPress, PlayerRole::PressingForward)];

fn preferred_attacking_substitute_role(style: PlayStyle) -> Option<PlayerRole> {
    ATTACKING_SUBSTITUTE_ROLES
        .iter()
        .find(|(preferred_by, _)| *preferred_by == style)
        .map(|&(_, role)| role)
}

/// Whether the AI's substitutions read `role` in a player of `position`'s line: a role that no
/// resolver reads still changes a match the AI manages (delegated, spectated, finished early)
/// when it decides which bench player comes on.
pub(crate) fn substitution_reads_role(role: PlayerRole, position: Position) -> bool {
    position == Position::Forward
        && ATTACKING_SUBSTITUTE_ROLES
            .iter()
            .any(|&(_, preferred)| preferred == role)
}

/// Ahead: a defender for a forward, keeping someone up there to hold the ball.
fn protect_the_lead<R: Rng>(
    obs: &AiObservation<'_>,
    profile: &AiProfile,
    rng: &mut R,
) -> Option<MatchCommand> {
    let forwards: Vec<&PlayerData> = obs
        .team
        .players
        .iter()
        .filter(|p| p.position == Position::Forward && obs.available(p))
        .collect();

    if forwards.len() <= A_FORWARD_TO_CHASE_CLEARANCES {
        return None;
    }

    let player_off = least_missed(&forwards, obs, profile, rng)?;
    let defender_on = find_best_bench_replacement(
        obs.bench,
        Position::Defender,
        player_off.position,
        obs,
        None,
    )?;

    Some(MatchCommand::Substitute {
        side: obs.side,
        player_off_id: player_off.id.clone(),
        player_on_id: defender_on.id.clone(),
    })
}

/// Which of these players will be missed least — that is, who is most spent.
///
/// The old code took `candidates.last()` and `forwards.first()`: the last
/// defender or midfielder the squad list happened to hold, and the first
/// forward. Squad order is an artefact of how the side was built, so the same
/// player came off every time and it was never the tired one.
///
/// The roll is the in-match twin of the lineup picker's misjudgement. Two
/// players within a few points of each other look identical from the touchline,
/// and a manager who has seen less football takes the wrong one off more often.
/// It decides which of two close calls he lands on, never whether he acts.
fn least_missed<'a, R: Rng>(
    candidates: &[&'a PlayerData],
    obs: &AiObservation<'_>,
    profile: &AiProfile,
    rng: &mut R,
) -> Option<&'a PlayerData> {
    let mut ranked: Vec<(&'a PlayerData, f64)> = candidates
        .iter()
        .map(|player| (*player, obs.condition_of(player)))
        .collect();
    // Ties broken on id, so the same match played twice names the same player.
    ranked.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.id.cmp(&b.0.id))
    });

    let (spent, spent_condition) = *ranked.first()?;
    let Some(&(next, next_condition)) = ranked.get(1) else {
        return Some(spent);
    };

    let misjudgement = (1.0 - profile.experience as f64 / 100.0) / 2.0;
    if next_condition - spent_condition <= TOO_CLOSE_TO_CALL
        && rng.random_range(0.0..1.0f64) < misjudgement
    {
        return Some(next);
    }
    Some(spent)
}

/// The best player on the bench for a given job.
///
/// "On the bench" is not the same as "available": a substituted player is pushed
/// back onto the same list, so every search here goes through
/// [`AiObservation::available`] rather than reading the list directly.
fn find_best_bench_replacement<'a>(
    bench: &'a [PlayerData],
    preferred_position: Position,
    entering_line: Position,
    obs: &AiObservation<'_>,
    preferred_role: Option<PlayerRole>,
) -> Option<&'a PlayerData> {
    // What he would bring, which is what every search below ranks by: his rating, at the share
    // his condition leaves him, in the line he enters. A substitute takes the replaced player's
    // line (`entering_line`), which is not always the one the manager hoped to fill, so a
    // higher-rated player who is out of position there, or spent, can bring less than a
    // slightly lower-rated one who can play it fresh.
    let brings = |p: &PlayerData| {
        p.overall() * condition_factor(obs.condition_of(p)) * p.familiarity_in(entering_line)
    };
    // A stable sort, best first: of two who bring the same, the one listed first on the bench.
    let best = |mut candidates: Vec<&'a PlayerData>| {
        candidates.sort_by(|a, b| {
            brings(b)
                .partial_cmp(&brings(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        candidates.first().copied()
    };
    let available = || bench.iter().filter(|p| obs.available(p));

    // A role preference first: a position-and-role match.
    if let Some(role) = preferred_role
        && let Some(on) = best(
            available()
                .filter(|p| p.position == preferred_position && p.role == role)
                .collect(),
        )
    {
        return Some(on);
    }
    // Then the position.
    if let Some(on) = best(
        available()
            .filter(|p| p.position == preferred_position)
            .collect(),
    ) {
        return Some(on);
    }
    // Then anyone.
    best(available().collect())
}

// ---------------------------------------------------------------------------
// Tactical change logic
// ---------------------------------------------------------------------------

/// Most of the last ten minutes spent in our own half. Six was enough when the
/// reaction was a one-in-a-hundred roll on top of it; without the roll the
/// reading has to carry the decision by itself.
const PINNED_BACK: usize = 7;

fn consider_tactic_change(obs: &AiObservation<'_>, profile: &AiProfile) -> Option<MatchCommand> {
    // A Visionary reaches for a different shape before a different label. The
    // chain of formations ends, so this fires at most twice in a match and then
    // he changes the instructions like everyone else.
    if profile.personality == AiPersonality::Visionary
        && obs.goal_diff < 0
        && obs.minute >= CHASE_ONE_GOAL_FROM
        && let Some(formation) = bolder_formation(&obs.team.formation)
    {
        return Some(MatchCommand::ChangeFormation {
            side: obs.side,
            formation: formation.to_string(),
        });
    }

    if let Some(target) = target_play_style(obs)
        && target != obs.team.play_style
    {
        return Some(MatchCommand::ChangePlayStyle {
            side: obs.side,
            play_style: target,
        });
    }

    // Already wearing the right shirt. There are still nine dials underneath it.
    turn_a_dial(obs)
}

/// The most of the four under-priced dials (see [`under_priced_dials`]) any one
/// side may hold at once.
///
/// This is the one copy of the rule. It lives here because the engine is what
/// prices the dials, and it is public because `ofm_core::ai_tactics` rations
/// the plan a club takes *into* a match by the same rule: it converts its
/// settings to a [`TacticsConfig`] and asks, rather than keeping a second copy.
/// A manager who could turn these dials freely at eighty minutes would undo
/// between the whistles exactly what the blueprints ration between matches.
pub const MAX_UNDER_PRICED_DIALS: usize = 2;

/// How many of the four dials `--phase-sweep` found the engine pricing
/// one-sidedly a side is holding: a low or very low line, a compact shape, a
/// narrow width and a long counter-press. The engine now charges for all four,
/// but has not been shown to charge them in full; the ration can go when a
/// fresh sweep shows they trade evenly.
pub fn under_priced_dials(tactics: &TacticsConfig) -> usize {
    [
        matches!(
            tactics.defensive_line,
            DefensiveLine::VeryLow | DefensiveLine::Low
        ),
        tactics.defensive_shape == DefensiveShape::Compact,
        tactics.width == TacticsPitchWidth::Narrow,
        tactics.counter_press_duration == CounterPressDuration::Long,
    ]
    .iter()
    .filter(|held| **held)
    .count()
}

/// One instruction, shouted from the touchline.
///
/// The moves are in the order a manager would reach for them, and the first one
/// that changes anything and stays inside the ration is the one he gives.
fn turn_a_dial(obs: &AiObservation<'_>) -> Option<MatchCommand> {
    let reach_for: &[TacticalDial] = if chasing(obs) {
        // Squeeze the pitch from the other end: a higher line, quicker breaks,
        // and press them when the ball is lost. None of these is a dial the
        // engine gives away, so the ration never bites on this side of it.
        &[
            TacticalDial::DefensiveLine(DefensiveLine::High),
            TacticalDial::BreakSpeed(BreakSpeed::Fast),
            TacticalDial::PressingIntensity(PressingIntensity::Aggressive),
        ]
    } else if obs.goal_diff > 0 && obs.minute >= SEE_OUT_A_LEAD_FROM {
        // Drop, narrow the gaps, and stop chasing. The first two are rationed
        // dials, so a side already holding two of them gets the third move.
        &[
            TacticalDial::DefensiveLine(DefensiveLine::Low),
            TacticalDial::DefensiveShape(DefensiveShape::Compact),
            TacticalDial::PressingIntensity(PressingIntensity::Passive),
        ]
    } else {
        return None;
    };

    for dial in reach_for {
        let mut trial = obs.team.tactics.clone();
        dial.set_on(&mut trial);
        if trial != obs.team.tactics && under_priced_dials(&trial) <= MAX_UNDER_PRICED_DIALS {
            return Some(MatchCommand::ChangeTacticalDial {
                side: obs.side,
                dial: *dial,
            });
        }
    }

    None
}

/// How this side ought to be playing, given where the match has got to.
///
/// Only ever names a way of playing that the position calls for. There is no
/// branch returning "back to normal", which is what stops a side changing its
/// mind every time it looks up — see the note on hysteresis at the top of the
/// file.
fn target_play_style(obs: &AiObservation<'_>) -> Option<PlayStyle> {
    // Two down is two down. At the interval or at eighty, the answer is the same.
    if obs.goal_diff <= -2 {
        return Some(PlayStyle::Attacking);
    }

    // One down, with the hour gone. A side already pressing high is committed as
    // far up the pitch as this would take it.
    if obs.goal_diff == -1 && obs.minute >= CHASE_ONE_GOAL_FROM {
        return (obs.team.play_style != PlayStyle::HighPress).then_some(PlayStyle::Attacking);
    }

    if obs.goal_diff >= 1 && obs.minute >= SEE_OUT_A_LEAD_FROM {
        return Some(PlayStyle::Defensive);
    }

    // Pinned in for most of the last ten minutes with nothing to chase. A side
    // that is behind should be attacking its way out of this, not absorbing it.
    if obs.goal_diff >= 0 && obs.pressure_ticks >= PINNED_BACK {
        return Some(PlayStyle::Defensive);
    }

    None
}

/// The next shape up from this one, or nothing if there is no obvious next one.
fn bolder_formation(current: &str) -> Option<&'static str> {
    match current {
        "4-4-2" => Some("4-3-3"),
        "4-3-3" | "4-5-1" => Some("4-2-3-1"),
        _ => None,
    }
}

#[cfg(test)]
mod bench_fallback_tests {
    use super::{
        find_best_bench_replacement, preferred_attacking_substitute_role, substitution_reads_role,
    };
    use crate::live_match::LiveMatchState;
    use crate::types::{
        MatchConfig, PlayStyle, PlayerData, PlayerRole, Position, Side, TacticsConfig, TeamData,
    };

    fn player(id: &str, position: Position, skill: u8) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position,
            ovr: skill,
            condition: 100,
            fitness: 100,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
            pace: skill,
            stamina: skill,
            strength: skill,
            agility: skill,
            passing: skill,
            shooting: skill,
            tackling: skill,
            dribbling: skill,
            defending: skill,
            positioning: skill,
            vision: skill,
            decisions: skill,
            composure: skill,
            aggression: skill,
            teamwork: skill,
            leadership: skill,
            handling: skill,
            reflexes: skill,
            aerial: skill,
            traits: vec![],
            role: PlayerRole::Standard,
        }
    }

    fn eleven(prefix: &str) -> TeamData {
        let lines = [
            Position::Goalkeeper,
            Position::Defender,
            Position::Defender,
            Position::Defender,
            Position::Defender,
            Position::Midfielder,
            Position::Midfielder,
            Position::Midfielder,
            Position::Midfielder,
            Position::Forward,
            Position::Forward,
        ];
        TeamData {
            id: prefix.to_string(),
            name: prefix.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: TacticsConfig::default(),
            players: lines
                .iter()
                .enumerate()
                .map(|(n, line)| player(&format!("{prefix}_{n}"), *line, 60))
                .collect(),
        }
    }

    /// Given a bench with no defender on it: a midfielder rated 72 who is at home at the back
    /// but out of position up front (0.90), and one rated 68 who is out of position at the back
    /// (0.90) but can play up front (0.967),
    /// When the manager looks for a defender to replace a forward (seeing out a lead), and so
    /// falls back to anyone,
    /// Then the 68 comes on: a substitute takes the forward's line, where he brings
    /// 68 x 0.967 = 65.8 against the 72's 72 x 0.90 = 64.8.
    #[test]
    fn the_fallback_ranks_by_the_line_the_substitute_enters() {
        let mut at_home_at_the_back = player("sub_72", Position::Midfielder, 72);
        at_home_at_the_back.line_familiarity = [0.9, 1.0, 1.0, 0.90];
        let mut can_play_up_front = player("sub_68", Position::Midfielder, 68);
        can_play_up_front.line_familiarity = [0.9, 0.90, 1.0, 1.0 - 0.10 / 3.0];
        let state = LiveMatchState::new(
            eleven("h"),
            eleven("a"),
            MatchConfig::default(),
            vec![at_home_at_the_back, can_play_up_front],
            vec![],
            false,
        );
        let obs = state.observe(Side::Home);

        let on = find_best_bench_replacement(
            obs.bench,
            Position::Defender,
            Position::Forward,
            &obs,
            None,
        )
        .expect("someone comes on");

        assert_eq!(on.id, "sub_68");
    }

    /// A substitute of `skill` at `condition`.
    fn substitute(id: &str, position: Position, skill: u8, condition: u8) -> PlayerData {
        PlayerData {
            condition,
            ..player(id, position, skill)
        }
    }

    /// The first name the search returns for `preferred` (and `role`), entering `entering_line`.
    fn first_choice(
        bench: Vec<PlayerData>,
        preferred: Position,
        entering_line: Position,
        role: Option<PlayerRole>,
    ) -> String {
        let state = LiveMatchState::new(
            eleven("h"),
            eleven("a"),
            MatchConfig::default(),
            bench,
            vec![],
            false,
        );
        let obs = state.observe(Side::Home);
        find_best_bench_replacement(obs.bench, preferred, entering_line, &obs, role)
            .expect("someone comes on")
            .id
            .clone()
    }

    /// Given two defenders on the bench: one rated 70 but spent (condition 30) and one rated 65
    /// and fresh,
    /// When the manager looks for a defender,
    /// Then the 65 comes on: the 70 plays at 0.6 + 0.4 x 0.3 = 0.72 of himself, 50.4 against 65.
    #[test]
    fn a_spent_substitute_is_passed_over_for_a_fresh_one() {
        let bench = vec![
            substitute("spent_70", Position::Defender, 70, 30),
            substitute("fresh_65", Position::Defender, 65, 100),
        ];
        assert_eq!(
            first_choice(bench, Position::Defender, Position::Defender, None),
            "fresh_65"
        );
    }

    /// Given the same pair as midfielders, and no defender on the bench,
    /// When the manager looks for a defender and so falls back to anyone,
    /// Then the fresh 65 comes on.
    #[test]
    fn the_fallback_passes_over_a_spent_substitute_for_a_fresh_one() {
        let bench = vec![
            substitute("spent_70", Position::Midfielder, 70, 30),
            substitute("fresh_65", Position::Midfielder, 65, 100),
        ];
        assert_eq!(
            first_choice(bench, Position::Defender, Position::Defender, None),
            "fresh_65"
        );
    }

    /// Given the same pair as pressing forwards,
    /// When a pressing side looks for a pressing forward,
    /// Then the fresh 65 comes on.
    #[test]
    fn a_pressing_side_passes_over_a_spent_pressing_forward_for_a_fresh_one() {
        let mut spent = substitute("spent_70", Position::Forward, 70, 30);
        spent.role = PlayerRole::PressingForward;
        let mut fresh = substitute("fresh_65", Position::Forward, 65, 100);
        fresh.role = PlayerRole::PressingForward;
        assert_eq!(
            first_choice(
                vec![spent, fresh],
                Position::Forward,
                Position::Forward,
                Some(PlayerRole::PressingForward)
            ),
            "fresh_65"
        );
    }

    /// Given a side playing High Press, and sides that do not,
    /// When the AI chooses the role it wants in the forward it brings on,
    /// Then a pressing side wants a Pressing Forward and the others want none.
    #[test]
    fn only_a_pressing_side_wants_a_pressing_forward_on() {
        assert_eq!(
            preferred_attacking_substitute_role(PlayStyle::HighPress),
            Some(PlayerRole::PressingForward)
        );
        assert_eq!(
            preferred_attacking_substitute_role(PlayStyle::Balanced),
            None
        );
    }

    /// Given the role the AI prefers in a substitute,
    /// When the screens ask whether the substitutions read a role in a line,
    /// Then the preferred role counts for a forward and for no other line, and another role never.
    #[test]
    fn the_substitutions_read_the_preferred_role_in_the_forward_line_only() {
        assert!(substitution_reads_role(
            PlayerRole::PressingForward,
            Position::Forward
        ));
        assert!(!substitution_reads_role(
            PlayerRole::PressingForward,
            Position::Midfielder
        ));
        assert!(!substitution_reads_role(
            PlayerRole::PressingForward,
            Position::Defender
        ));
        assert!(!substitution_reads_role(
            PlayerRole::DeepLyingForward,
            Position::Forward
        ));
    }
}

#[cfg(test)]
mod serious_injury_tests {
    use super::{AiPersonality, AiProfile, ai_decide};
    use crate::event::EventType;
    use crate::live_match::{LiveMatchState, MatchCommand, MatchPhase};
    use crate::test_support::{full_side, play_minute, player};
    use crate::types::{MatchConfig, PlayStyle, PlayerData, Position, Side};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn manager() -> AiProfile {
        AiProfile {
            reputation: 500,
            experience: 50,
            personality: AiPersonality::Pragmatist,
        }
    }

    /// The first half of a match in which the home side has `bench`.
    fn first_half(bench: Vec<PlayerData>) -> LiveMatchState {
        let mut state = LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            MatchConfig::default(),
            bench,
            vec![],
            false,
        );
        state.test_set_phase(MatchPhase::FirstHalf);
        state
    }

    /// Who the home manager takes off and who he brings on, as he looks at the match now.
    fn change_made(state: &LiveMatchState) -> Option<(String, String)> {
        ai_decide(
            state,
            Side::Home,
            &manager(),
            &mut StdRng::seed_from_u64(1843),
        )
        .into_iter()
        .find_map(|command| match command {
            MatchCommand::Substitute {
                player_off_id,
                player_on_id,
                ..
            } => Some((player_off_id, player_on_id)),
            _ => None,
        })
    }

    /// A player whose every attribute the manager rates him by is `rating`.
    fn rated(id: &str, position: Position, rating: u8) -> PlayerData {
        PlayerData {
            pace: rating,
            stamina: rating,
            strength: rating,
            passing: rating,
            shooting: rating,
            tackling: rating,
            dribbling: rating,
            defending: rating,
            positioning: rating,
            vision: rating,
            decisions: rating,
            ..player(id, position)
        }
    }

    /// Given a defender off injured in the first half, and a bench with two defenders rated 60 and
    /// 65 and a forward rated 80,
    /// When the manager looks at the match,
    /// Then the better of the two defenders comes on for him at once: the injured player's line
    ///      decides, and it does not wait for a moment to take stock.
    #[test]
    fn the_best_player_for_his_line_comes_on_for_an_injured_player() {
        let mut state = first_half(vec![
            rated("h_sub_60", Position::Defender, 60),
            rated("h_sub_65", Position::Defender, 65),
            rated("h_sub_80", Position::Forward, 80),
        ]);
        assert_eq!(change_made(&state), None);

        state.take_off_injured(Side::Home, "h_def1");

        assert_eq!(
            change_made(&state),
            Some(("h_def1".to_string(), "h_sub_65".to_string()))
        );
    }

    /// Given a defender off injured and every substitution used,
    /// When the manager looks at the match,
    /// Then nobody comes on: the side plays on a player short.
    #[test]
    fn a_side_with_no_substitution_left_plays_on_short_after_an_injury() {
        let mut state = first_half(
            (0..6)
                .map(|n| player(&format!("h_sub{n}"), Position::Midfielder))
                .collect(),
        );
        for n in 0..4 {
            state
                .apply_command(MatchCommand::Substitute {
                    side: Side::Home,
                    player_off_id: format!("h_mid{n}"),
                    player_on_id: format!("h_sub{n}"),
                })
                .unwrap();
        }
        state.take_off_injured(Side::Home, "h_def1");
        assert!(change_made(&state).is_some());
        state
            .apply_command(MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_fwd0".into(),
                player_on_id: "h_sub4".into(),
            })
            .unwrap();

        assert_eq!(change_made(&state), None);
    }

    /// Given the goalkeeper off injured and a reserve keeper on the bench,
    /// When the manager looks at the match,
    /// Then the reserve comes on for the injured keeper, and no outfielder makes way.
    #[test]
    fn the_reserve_keeper_comes_on_for_an_injured_keeper() {
        let mut state = first_half(vec![
            rated("h_sub_80", Position::Midfielder, 80),
            player("h_sub_gk", Position::Goalkeeper),
        ]);

        state.take_off_injured(Side::Home, "h_gk");

        assert_eq!(
            change_made(&state),
            Some(("h_gk".to_string(), "h_sub_gk".to_string()))
        );
    }

    /// Who the home manager orders into goal from the outfield, as he looks at the match now.
    fn ordered_into_goal(state: &LiveMatchState) -> Option<String> {
        let commands = ai_decide(
            state,
            Side::Home,
            &manager(),
            &mut StdRng::seed_from_u64(1843),
        );
        commands.into_iter().find_map(|command| match command {
            MatchCommand::PutInGoal { player_id, .. } => Some(player_id),
            _ => None,
        })
    }

    /// Given the goalkeeper off, by a red card or injured, and a bench without a keeper,
    /// When the manager looks at the match,
    /// Then the best outfielder at keeping goal goes in, and nobody comes on before that.
    #[test]
    fn the_best_outfielder_goes_in_goal_without_a_reserve_keeper() {
        for injured in [false, true] {
            let mut home = full_side("h");
            home.players[7].reflexes = 90;
            let mut state = LiveMatchState::new(
                home,
                full_side("a"),
                MatchConfig::default(),
                vec![player("h_sub", Position::Midfielder)],
                vec![],
                false,
            );
            let mut rng = StdRng::seed_from_u64(1843);
            state.step_minute(&mut rng).unwrap();
            if injured {
                state.take_off_injured(Side::Home, "h_gk");
            } else {
                state.test_send_off("h_gk");
            }

            assert_eq!(ordered_into_goal(&state), Some("h_mid2".to_string()));
            assert_eq!(change_made(&state), None);
        }
    }

    /// Given the goalkeeper sent off with a reserve keeper on the bench but no substitution left,
    /// When the manager looks at the match,
    /// Then an outfielder goes in goal.
    #[test]
    fn an_outfielder_goes_in_goal_when_the_reserve_keeper_cannot_come_on() {
        let mut bench: Vec<PlayerData> = (0..5)
            .map(|n| player(&format!("h_sub{n}"), Position::Midfielder))
            .collect();
        bench.push(player("h_sub_gk", Position::Goalkeeper));
        let mut state = first_half(bench);
        for (n, off) in ["h_mid0", "h_mid1", "h_mid2", "h_mid3", "h_fwd0"]
            .into_iter()
            .enumerate()
        {
            state
                .apply_command(MatchCommand::Substitute {
                    side: Side::Home,
                    player_off_id: off.into(),
                    player_on_id: format!("h_sub{n}"),
                })
                .unwrap();
        }
        state.test_send_off("h_gk");

        assert_eq!(change_made(&state), None);
        assert_eq!(ordered_into_goal(&state), Some("h_def0".to_string()));
    }

    /// Given a level match whose home keeper goes off in the last minute of extra time, with a
    ///       reserve keeper on the bench,
    /// When the manager looks at the match before the shootout, which no substitute may join,
    /// Then an outfielder goes in goal, and kicks last, as a goalkeeper does.
    #[test]
    fn an_outfielder_keeps_goal_in_the_shootout_after_the_keeper_goes_off() {
        let mut state = LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            MatchConfig {
                foul_probability: 0.0,
                penalty_probability: 0.0,
                yellow_card_probability: 0.0,
                ..MatchConfig::default()
            },
            vec![player("h_sub_gk", Position::Goalkeeper)],
            vec![],
            true,
        );
        let mut rng = StdRng::seed_from_u64(1843);
        while state.phase() != MatchPhase::ExtraTimeEnd {
            state.step_minute(&mut rng).unwrap();
            state.test_set_score(0, 0);
        }
        state.take_off_injured(Side::Home, "h_gk");

        let stand_in = ordered_into_goal(&state).expect("somebody goes in goal");
        state
            .apply_command(MatchCommand::PutInGoal {
                side: Side::Home,
                player_id: stand_in.clone(),
            })
            .unwrap();
        state.step_minute(&mut rng).unwrap();

        assert_eq!(state.phase(), MatchPhase::PenaltyShootout);
        let order = state.shootout_order(Side::Home).unwrap().player_ids;
        assert_eq!((order.len(), order.last()), (10, Some(&stand_in)));
    }

    /// Given the goalkeeper sent off while a defender is off injured,
    /// When the manager looks at the match,
    /// Then the reserve keeper comes on for the injured defender: a fit player need not make way.
    #[test]
    fn an_injured_outfielder_makes_way_for_the_reserve_keeper() {
        let mut state = first_half(vec![player("h_sub_gk", Position::Goalkeeper)]);
        state.take_off_injured(Side::Home, "h_def1");
        state.test_send_off("h_gk");

        assert_eq!(
            change_made(&state),
            Some(("h_def1".to_string(), "h_sub_gk".to_string()))
        );
    }

    /// Given a side two down in the first half with nobody on the bench, one of whose players is
    /// hurt this minute,
    /// When he goes off,
    /// Then the manager takes stock at once and attacks; had he played on, it would have waited.
    #[test]
    fn a_manager_left_short_by_an_injury_takes_stock_at_once() {
        let config = MatchConfig {
            foul_probability: 1.0,
            injury_probability: 1.0,
            yellow_card_probability: 0.0,
            ..MatchConfig::default()
        };
        let mut state = LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            config,
            vec![],
            vec![],
            false,
        );
        let mut rng = StdRng::seed_from_u64(1843);
        let style_chosen = |state: &LiveMatchState| {
            ai_decide(
                state,
                Side::Home,
                &manager(),
                &mut StdRng::seed_from_u64(1843),
            )
            .into_iter()
            .find_map(|command| match command {
                MatchCommand::ChangePlayStyle { play_style, .. } => Some(play_style),
                _ => None,
            })
        };
        // An outfielder hurt in a minute that gives the manager nothing else to look up for: an
        // empty goal is filled before anything else.
        let hurt = loop {
            let events = play_minute(&mut state, &mut rng).events;
            state.test_set_score(0, 2);
            let injury = events.into_iter().find(|event| {
                event.event_type == EventType::Injury
                    && event.side == Side::Home
                    && event.player_id.as_deref() != Some("h_gk")
            });
            if let Some(player) = injury.and_then(|event| event.player_id)
                && style_chosen(&state).is_none()
            {
                break player;
            }
        };
        assert_eq!(state.phase(), MatchPhase::FirstHalf);

        state.take_off_injured(Side::Home, &hurt);

        assert_eq!(style_chosen(&state), Some(PlayStyle::Attacking));
    }
}
