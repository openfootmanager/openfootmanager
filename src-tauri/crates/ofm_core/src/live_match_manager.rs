// Squad selection and the domain → engine conversion live in `turn::squad`,
// which is where the crate's boundary rule puts them: `engine` has no knowledge
// of `domain`, and `ofm_core/turn/` is the single bridge between the two. The
// live path and the instant path both build their sides from there, so there is
// one answer to "who is playing" rather than one per code path.
use crate::custom_tactics::INVALID_FORMATION_ERROR;
use crate::player_rating::{formation_slots, parse_formation, team_slots_for};
use crate::turn::MatchInjuries;
use crate::turn::matchday_lookups::{MatchdayLookups, SquadsAtKickOff};
pub use crate::turn::squad::auto_select_set_pieces;
use crate::turn::squad::{
    admitted_roles_for_slots, best_eleven_for, build_team_with_bench_from, domain_to_engine_role,
    domain_to_engine_tactics, engine_line, line_familiarity, morale_factor, set_piece_takers_among,
    slot_admits_engine_role, slot_at_simulated_line,
};

use rand_chacha::ChaCha12Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

use crate::game::Game;

use domain::league::FixtureStatus;
use domain::manager::Manager;
use domain::player::{Player, Position as DomainPosition};
use domain::team::{MatchRoles, PlayerRole as DomainPlayerRole};
use engine::ai::{self, AiPersonality, AiProfile};
use engine::{
    EventType, FieldedPlayer, IncidentKind, LiveMatchState, MatchCommand, MatchConfig, MatchEvent,
    MatchIncident, MatchPhase, MatchReport, MatchSnapshot, MinuteResult, Side, TeamData,
};

const LIVE_MATCH_NO_LEAGUE_ERROR: &str = "be.error.liveMatch.noLeague";

/// Upper bound on minutes a single match can run: 120 of extra time plus generous stoppage.
/// Used only to keep a caller-supplied step count from over-reserving.
const MAX_MATCH_MINUTES: usize = 140;

/// Phases a fast-forward has to stop at, because the manager is owed a decision:
/// a team talk at either interval, or the shootout order before penalties.
fn phase_needs_manager(phase: MatchPhase) -> bool {
    matches!(
        phase,
        MatchPhase::HalfTime | MatchPhase::ExtraTimeHalfTime | MatchPhase::PenaltyShootout
    )
}
/// Shared with [`crate::matchday`], which refuses a competition index that names no competition
/// rather than quietly playing the fixture out of whatever the legacy mirror holds. One key, so
/// the two refusals cannot drift into saying different things about the same failure.
pub(crate) const LIVE_MATCH_FIXTURE_NOT_FOUND_ERROR: &str = "be.error.liveMatch.fixtureNotFound";
const LIVE_MATCH_FIXTURE_NOT_SCHEDULED_ERROR: &str = "be.error.liveMatch.fixtureNotScheduled";
/// A side with nobody available cannot play. Refused here rather than handed to
/// the engine, which has no way to resolve a pass, a shot or a goalkeeper.
const LIVE_MATCH_EMPTY_SQUAD_ERROR: &str = "be.error.liveMatch.emptySquad";

fn resolve_match_role_assignment(
    assigned_id: &Option<String>,
    starter_ids: &HashSet<String>,
    fallback_id: Option<String>,
) -> Option<String> {
    if let Some(player_id) = assigned_id
        && starter_ids.contains(player_id)
    {
        return Some(player_id.clone());
    }

    fallback_id
}

fn apply_saved_match_roles(
    match_state: &mut LiveMatchState,
    side: Side,
    match_roles: &MatchRoles,
    starter_ids: &[String],
    auto_selection: (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ),
) {
    let starter_id_set = starter_ids.iter().cloned().collect::<HashSet<_>>();
    let (auto_captain, auto_penalty, auto_free_kick, auto_corner) = auto_selection;

    if let Some(player_id) =
        resolve_match_role_assignment(&match_roles.captain, &starter_id_set, auto_captain)
    {
        let _ = match_state.apply_command(MatchCommand::SetCaptain { side, player_id });
    }

    if let Some(player_id) =
        resolve_match_role_assignment(&match_roles.penalty_taker, &starter_id_set, auto_penalty)
    {
        let _ = match_state.apply_command(MatchCommand::SetPenaltyTaker { side, player_id });
    }

    if let Some(player_id) = resolve_match_role_assignment(
        &match_roles.free_kick_taker,
        &starter_id_set,
        auto_free_kick,
    ) {
        let _ = match_state.apply_command(MatchCommand::SetFreeKickTaker { side, player_id });
    }

    if let Some(player_id) =
        resolve_match_role_assignment(&match_roles.corner_taker, &starter_id_set, auto_corner)
    {
        let _ = match_state.apply_command(MatchCommand::SetCornerTaker { side, player_id });
    }
}

// ---------------------------------------------------------------------------
// MatchMode — how the user wants to experience this match
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchMode {
    /// User controls their team live (full interactivity)
    Live,
    /// User watches as spectator (no interaction, can control speed)
    Spectator,
    /// Instantly simulate — no UI, just get the result
    Instant,
}

// ---------------------------------------------------------------------------
// LiveMatchSession — wraps LiveMatchState + metadata for Tauri layer
// ---------------------------------------------------------------------------

/// A shootout order for a side the user does not manage, or from a user who manages neither.
const SHOOTOUT_ORDER_NOT_YOUR_SIDE: &str = "be.error.liveMatch.shootoutOrderNotYourSide";
const NOT_YOUR_SIDE: &str = "be.error.liveMatch.notYourSide";

/// The slots a side fields, as its club set them when the match was built: its formation's, each
/// moved within its line where the manager moved it (`team_slots_for`). Held with the formation they
/// were taken for, because a formation changed in play is the formation's own again.
#[derive(Debug, Clone)]
struct SideSlots {
    formation: String,
    slots: Vec<DomainPosition>,
}

pub struct LiveMatchSession {
    pub match_state: LiveMatchState,
    pub rng: ChaCha12Rng,
    pub mode: MatchMode,
    /// Index into the fixtures of the competition identified by
    /// `competition_id` — NOT necessarily into `game.league`, which
    /// `sync_legacy_league` resets to the user's domestic league.
    pub fixture_index: usize,
    /// Stable identity of the selected fixture, checked again before finish.
    pub fixture_id: String,
    /// Id of the competition (league or cup) this fixture belongs to; the
    /// finish path uses it to apply the report to the right competition.
    pub competition_id: String,
    /// The matchday and table of the user's own league, as they stood before any of today's
    /// fixtures were played, for the round digest.
    ///
    /// Not the round of the competition being played, which on a cup day is another one. The digest
    /// describes the user's league round, so it needs that league's baseline — and it has to be
    /// captured here, at session creation, because the GUI simulates the rest of the round
    /// immediately afterwards. Reading the table at finish time instead reports every delta as
    /// zero, since by then the round has been played.
    ///
    /// `None` when the user has no competition, in which case the finish path falls back to
    /// today's context, and in a match nobody watches.
    pub league_round_context: Option<crate::matchday::LeagueRoundContext>,
    pub home_team_id: String,
    pub away_team_id: String,
    pub user_side: Option<Side>,
    pub ai_home: AiProfile,
    pub ai_away: AiProfile,
    /// The career this match belongs to (`Game::career_token` when it was started), so a screen's
    /// step, command or finish meant for another career is refused instead of landing here.
    pub career_token: u64,
    /// Both clubs' players as the game knows them, by id, so a swap before kick-off can work
    /// out what the newcomer's slot asks of him (`refit_pre_match_swap`). Empty in a match nobody
    /// watches, where no one can swap.
    squad_players: HashMap<String, Player>,
    /// The roles the user's team has saved, by player, as the session last saw them: seeded when
    /// the match is built and kept current by `follow_saved_role_before_kick_off` (a role saved
    /// for one player) and `follow_saved_roles_before_kick_off` (a save that rewrites them all:
    /// a formation, an eleven, a tactic), so bulk hand-offs can find roles that were removed.
    saved_roles: HashMap<String, DomainPlayerRole>,
    /// The role intended for each player, including a session choice temporarily suppressed by a slot.
    intended_roles: HashMap<String, engine::PlayerRole>,
    /// What each side's slots were when the match was built: see `SideSlots`.
    home_slots: SideSlots,
    away_slots: SideSlots,
    /// What each side was expected to take from this league match, frozen when it kicked off
    /// (#1509): a formation changed in play cannot move what the boards judge it against. `None`
    /// for a match nobody is judged on.
    pub expected_points: Option<domain::league::ExpectedPoints>,
    /// Who an injury in this match takes off the pitch.
    injuries: MatchInjuries,
}

impl LiveMatchSession {
    /// Step one minute and apply AI decisions for computer-controlled sides. An `Err` is the
    /// engine's refusal to play the minute, with nothing changed.
    pub fn step(&mut self) -> Result<MinuteResult, String> {
        let played = self.match_state.step_minute(&mut self.rng)?;
        let result = self.end_the_minute(played);

        // Apply AI decisions for non-user sides (only during playing phases)
        if !result.is_finished {
            self.apply_ai_decisions();
        }

        Ok(result)
    }

    /// `minute` with everyone it hurt badly off the pitch, and whom the manager lost in it. It is
    /// the last of the match when that, or a red card, leaves a side too short to play on: nobody
    /// on the touchline has a say first.
    fn end_the_minute(&mut self, mut minute: MinuteResult) -> MinuteResult {
        self.take_off_the_seriously_injured(&minute.events);
        let Some(mut abandoned) = self.match_state.abandon_for_a_short_side() else {
            minute.incidents = self.incidents_for_the_manager(&minute.events);
            return minute;
        };
        minute.events.append(&mut abandoned.events);
        MinuteResult {
            events: minute.events,
            ..abandoned
        }
    }

    /// Whom the manager's side lost in a minute with these `events`, in the order it happened: what
    /// the match stops for, so nobody when it does not go on. Only a live match has a side of his
    /// (`user_side_of`).
    fn incidents_for_the_manager(&self, events: &[MatchEvent]) -> Vec<MatchIncident> {
        let mut incidents: Vec<MatchIncident> = Vec::new();
        if !self.match_state.has_more_to_play() {
            return incidents;
        }
        for event in events
            .iter()
            .filter(|event| Some(event.side) == self.user_side)
        {
            let Some(player_id) = event.player_id.as_deref() else {
                continue;
            };
            let kind = match event.event_type {
                EventType::RedCard | EventType::SecondYellow => IncidentKind::SentOff,
                EventType::Injury if self.match_state.went_off_injured(player_id) => {
                    IncidentKind::SeriousInjury
                }
                _ => continue,
            };
            // He can be hurt twice in the minute he goes off.
            if incidents.iter().all(|other| other.player_id != player_id) {
                incidents.push(MatchIncident {
                    kind,
                    player_id: player_id.to_string(),
                });
            }
        }
        incidents
    }

    /// Everyone the minute hurt badly enough leaves the pitch, on either side and in every match.
    /// The engine says who is hurt; how badly is rolled on a stream of its own, so asking moves
    /// nothing in the match.
    fn take_off_the_seriously_injured(&mut self, events: &[MatchEvent]) {
        for event in events
            .iter()
            .filter(|event| event.event_type == EventType::Injury)
        {
            if let Some(player_id) = event.player_id.as_deref()
                && self.injuries.end_the_match_of(player_id)
            {
                self.match_state.take_off_injured(event.side, player_id);
            }
        }
    }

    /// Step multiple minutes at once (for fast-forward / instant sim).
    ///
    /// Stops early at full time **and when the match reaches a phase that needs the manager**.
    /// Callers decide what to do from the last result, so batching straight through half time
    /// would leave the last result reading "second half" and the half-time team talk would never
    /// be offered. Stopping on the transition means a caller sees the same sequence of decision
    /// points it would have seen stepping a minute at a time. For the same reason it stops after a
    /// minute in which the manager's side lost a player (`MinuteResult::incidents`).
    ///
    /// A minute the engine refuses ends the call too. The minutes played before it are returned, or
    /// the caller would never hear of them; the refusal is the answer to the next call.
    ///
    /// Use [`Self::run_to_completion`] to simulate a whole match without stopping.
    pub fn step_many(&mut self, count: u16) -> Result<Vec<MinuteResult>, String> {
        // Callers include MCP tools, where the count comes from a model and can be any u16.
        // Reserving for the request rather than for a plausible match would let `match_step(65535)`
        // allocate ~65k slots to return about 45.
        let mut results = Vec::with_capacity((count as usize).min(MAX_MATCH_MINUTES));
        let starting_phase = self.match_state.phase();
        for _ in 0..count {
            let result = match self.step() {
                Ok(result) => result,
                Err(_) if !results.is_empty() => break,
                Err(refusal) => return Err(refusal),
            };
            let finished = result.is_finished;
            let needs_manager = !result.incidents.is_empty()
                || (result.phase != starting_phase && phase_needs_manager(result.phase));
            results.push(result);
            if finished || needs_manager {
                break;
            }
        }
        Ok(results)
    }

    /// The rest of a match nobody is left to manage, played out at once: the AI takes the
    /// user's dugout too, as it does for a delegated match. For a caller that finishes a live
    /// match early (MCP `match_finish`): the user is gone, and a side the AI skips would play
    /// the rest of it with no substitutions and no replacement keeper (#1231).
    pub fn play_out_unmanaged(&mut self) -> Result<Vec<MinuteResult>, String> {
        self.user_side = None;
        self.run_to_completion()
    }

    /// Run the entire match to completion instantly. Nobody is asked anything on the way, so the
    /// AI fills a goal the manager left empty: no minute is played before somebody is in it.
    pub fn run_to_completion(&mut self) -> Result<Vec<MinuteResult>, String> {
        let mut results = Vec::with_capacity(100);
        loop {
            for side in [Side::Home, Side::Away] {
                if self.match_state.needs_a_keeper(side) {
                    self.let_the_ai_decide_for(side);
                }
            }
            let result = self.step()?;
            let finished = result.is_finished;
            results.push(result);
            if finished {
                break;
            }
        }
        Ok(results)
    }

    /// The match as the user may see it, with the position each starter plays. Of the shootout
    /// orders, only the user's own side's is filled in: the opponent's stays hidden until each kick
    /// is taken, and a match between two other clubs shows neither.
    pub fn snapshot(&self) -> MatchSnapshot {
        let mut snapshot = self.match_state.snapshot();
        snapshot.home_slot_positions = self.slot_position_names(Side::Home);
        snapshot.away_slot_positions = self.slot_position_names(Side::Away);
        if let (Some(shootout), Some(side)) = (snapshot.penalty_shootout.as_mut(), self.user_side) {
            let own_order = self.match_state.shootout_order(side);
            match side {
                Side::Home => shootout.home_order = own_order,
                Side::Away => shootout.away_order = own_order,
            }
        }
        snapshot
    }

    /// A manager's order for his own team. Every command names the side it is for; one for the
    /// other side, or for a match the user is not playing in (`user_side` None), is refused and
    /// changes nothing. The screens only ever build commands for the user's side, but an agent
    /// sends its own, and one naming the opponent took off their best players, made their keeper
    /// the penalty taker and rewrote their tactics (#1192). The AI picks the other side's orders
    /// (`apply_ai_decisions`), which do not come through here.
    pub fn apply_command(&mut self, cmd: MatchCommand) -> Result<(), String> {
        if self.user_side != Some(cmd.side()) {
            let refusal = match cmd {
                MatchCommand::SetShootoutOrder { .. } => SHOOTOUT_ORDER_NOT_YOUR_SIDE,
                _ => NOT_YOUR_SIDE,
            };
            return Err(refusal.into());
        }
        if let MatchCommand::PreMatchSwap {
            side,
            player_off_id,
            player_on_id,
        } = &cmd
        {
            let (side, off, on) = (*side, player_off_id.clone(), player_on_id.clone());
            let slot = self.slot_of(side, &off);
            self.match_state.apply_command(cmd)?;
            self.refit_pre_match_swap(side, &off, &on, slot.as_ref());
            return Ok(());
        }
        if matches!(cmd, MatchCommand::Substitute { .. }) {
            return self.apply_substitution(cmd);
        }
        if let MatchCommand::ChangeFormation { side, formation } = &cmd {
            let side = *side;
            // The engine reads any string leniently ("4-5-1-x" plays 4, 5 and 1) while the
            // slots are laid out by `parse_formation`; only an agent can send such a shape.
            if parse_formation(formation).is_none() {
                return Err(INVALID_FORMATION_ERROR.to_string());
            }
            let new_formation = formation.clone();
            let changes_shape = self.match_state.team(side).formation != new_formation;
            self.match_state.apply_command(cmd)?;
            if changes_shape {
                // A change of shape clears the slots the manager moved, as the club's own
                // `change_formation` does: changing back to the captured shape must not bring them
                // back. The same shape again keeps them.
                let held = match side {
                    Side::Home => &mut self.home_slots,
                    Side::Away => &mut self.away_slots,
                };
                *held = SideSlots {
                    slots: formation_slots(&new_formation),
                    formation: new_formation,
                };
            }
            self.sync_slot_roles(side);
            self.normalize_formation_roles(side);
            self.refit_formation_change(side);
            return Ok(());
        }
        if let MatchCommand::PutInGoal { side, .. } = &cmd {
            let side = *side;
            self.match_state.apply_command(cmd)?;
            self.normalize_formation_roles(side);
            return Ok(());
        }
        let role_change = match &cmd {
            MatchCommand::ChangePlayerRole {
                player_id, role, ..
            } => Some((player_id.clone(), *role)),
            _ => None,
        };
        self.match_state.apply_command(cmd)?;
        if let Some((player_id, role)) = role_change {
            self.intended_roles.insert(player_id, role);
        }
        Ok(())
    }

    /// `side`'s slots now: as its club set them when the match was built while it plays that
    /// formation, the formation's own after a change of shape.
    fn slots_of(&self, side: Side) -> Vec<DomainPosition> {
        let held = match side {
            Side::Home => &self.home_slots,
            Side::Away => &self.away_slots,
        };
        let formation = &self.match_state.team(side).formation;
        if &held.formation == formation {
            held.slots.clone()
        } else {
            formation_slots(formation)
        }
    }

    /// The formation slot `player_id` fills in `side`'s eleven: entry i plays slot i.
    fn slot_of(&self, side: Side, player_id: &str) -> Option<DomainPosition> {
        let team = self.match_state.team(side);
        let index = team.players.iter().position(|p| p.id == player_id)?;
        let slot = self.slots_of(side).get(index)?.clone();
        Some(slot_at_simulated_line(&slot, team.players[index].position))
    }

    /// The name of the position each of `side`'s eleven plays, by player id: `slot_of` for all.
    fn slot_position_names(&self, side: Side) -> HashMap<String, String> {
        let slots = self.slots_of(side);
        self.match_state
            .team(side)
            .players
            .iter()
            .zip(&slots)
            .map(|(player, slot)| {
                let position = slot_at_simulated_line(slot, player.position);
                (player.id.clone(), format!("{position:?}"))
            })
            .collect()
    }

    /// After a swap before kick-off, the newcomer plays at the familiarity of the slot he took,
    /// and the player he replaced, now on the bench, at his best in each line, as any bench
    /// player does. The engine cannot work either out: it knows lines, not slots. A change of
    /// formation moves starters between slots too: `refit_formation_change`.
    fn refit_pre_match_swap(
        &mut self,
        side: Side,
        off: &str,
        on: &str,
        slot: Option<&DomainPosition>,
    ) {
        self.refit_familiarity(side, on, slot);
        self.refit_on_the_bench(side, off);
        if let Some(slot) = slot {
            self.refit_swapped_in_role(side, on, slot);
        }
    }

    /// `player_id` plays at the familiarity of `slot`, or at his best in each line with none.
    fn refit_familiarity(&mut self, side: Side, player_id: &str, slot: Option<&DomainPosition>) {
        let Some(player) = self.squad_players.get(player_id) else {
            return;
        };
        let familiarity = line_familiarity(player, slot);
        if !self
            .match_state
            .set_line_familiarity(side, player_id, familiarity)
        {
            log::warn!("[live_match] before kick-off: {player_id} is not in the match");
        }
    }

    /// A starter who has gone to the bench before kick-off waits there as any bench player does: at
    /// his own position, at his best in each line, in the role meant for him.
    fn refit_on_the_bench(&mut self, side: Side, player_id: &str) {
        self.refit_familiarity(side, player_id, None);
        if let Some(player) = self.squad_players.get(player_id) {
            let line = engine_line(&player.natural_position);
            self.match_state.set_bench_position(side, player_id, line);
        }
        self.refit_intended_role_on_the_bench(side, player_id);
    }

    /// The user's side fields the eleven the match-day rule picks for the slots it plays now, each
    /// in his slot, as kick-off would with no eleven saved. `players` are the club's (or everyone)
    /// as the game has them now, so only who may play today is picked, and only from those already in
    /// the match. Refused, with nothing changed, once the match has kicked off.
    pub fn field_best_eleven_before_kick_off(&mut self, players: &[Player]) -> Result<(), String> {
        let side = self.user_side.ok_or_else(|| NOT_YOUR_SIDE.to_string())?;
        let slots = self.slots_of(side);
        let starters = starter_ids(self.match_state.team(side));
        let in_the_match: HashSet<&str> = self
            .match_state
            .bench(side)
            .iter()
            .map(|player| player.id.as_str())
            .chain(starters.iter().map(String::as_str))
            .collect();
        let team_id = &self.match_state.team(side).id;
        let club = crate::match_day_eligibility::club_players(players, team_id);
        let eleven: Vec<FieldedPlayer> =
            best_eleven_for(&club, &slots, |id| in_the_match.contains(id))
                .into_iter()
                .zip(&slots)
                .map(|(player, slot)| FieldedPlayer {
                    player_id: player.id.clone(),
                    line: engine_line(slot),
                    is_a_goalkeeper: player.natural_position == DomainPosition::Goalkeeper,
                })
                .collect();
        self.match_state.field_before_kick_off(side, &eleven)?;
        for player_id in starters {
            if eleven.iter().all(|fielded| fielded.player_id != player_id) {
                self.refit_on_the_bench(side, &player_id);
            }
        }
        self.sync_slot_roles(side);
        self.normalize_formation_roles(side);
        self.refit_formation_change(side);
        Ok(())
    }

    /// The newcomer plays his intended role when the new slot admits it.
    fn refit_swapped_in_role(&mut self, side: Side, on: &str, slot: &DomainPosition) {
        let Some(newcomer) = self
            .match_state
            .team(side)
            .players
            .iter()
            .find(|player| player.id == on)
        else {
            return;
        };
        let role = self.intended_role_at(on, slot);
        if role == newcomer.role {
            return;
        }
        if let Err(error) = self
            .match_state
            .apply_command(MatchCommand::ChangePlayerRole {
                side,
                player_id: on.to_string(),
                role,
            })
        {
            log::warn!("[live_match] pre-match swap: {on} did not take his role: {error}");
        }
    }

    /// After a change of shape before kick-off, every starter plays at the familiarity of the
    /// slot he now stands in: the engine regroups the eleven so that entry i plays slot i of the
    /// new formation, and cannot tell which slot within a line that is. A match in play keeps
    /// the familiarity each starter kicked off with (`PlayerData::line_familiarity` is his
    /// kick-off slot's), as a substitute keeps the line he came on in.
    fn refit_formation_change(&mut self, side: Side) {
        if self.match_state.phase() != MatchPhase::PreKickOff {
            return;
        }
        let slots = self.slots_of(side);
        let team = self.match_state.team(side);
        let starters: Vec<(String, DomainPosition)> = team
            .players
            .iter()
            .zip(slots)
            .map(|(player, slot)| (player.id.clone(), slot))
            .collect();
        for (player_id, slot) in starters {
            let Some(player) = self.squad_players.get(&player_id) else {
                continue;
            };
            let familiarity = line_familiarity(player, Some(&slot));
            if !self
                .match_state
                .set_line_familiarity(side, &player_id, familiarity)
            {
                log::warn!("[live_match] change of shape: {player_id} is not in the match");
            }
        }
    }

    /// The half-time talk's change of mood reaches the match: each listed player of the user's side
    /// plays the rest of it at the factor his new morale gives (`turn::squad::morale_factor`, the
    /// function that built it at kick-off), in the eleven or on the bench. `morales` is what the
    /// caller knows now, not this session's kick-off copy of the squad. A player of the club who is
    /// not in the match (the squad is bigger than a match day's) is skipped: that is the common
    /// case, not a fault. Returns how many players it reached; a session with no user side (a
    /// match nobody manages) reaches none.
    pub fn refit_morale(&mut self, morales: &[(String, u8)]) -> usize {
        let Some(side) = self.user_side else {
            return 0;
        };
        morales
            .iter()
            .filter(|(player_id, morale)| {
                self.match_state
                    .set_morale_factor(side, player_id, morale_factor(*morale))
            })
            .count()
    }

    /// Apply the intended role only while the player's current slot admits it.
    fn normalize_formation_roles(&mut self, side: Side) {
        let slots = self.slots_of(side);
        let team = self.match_state.team(side);
        let roles: Vec<_> = team
            .players
            .iter()
            .zip(slots)
            .map(|(player, slot)| {
                let slot = slot_at_simulated_line(&slot, player.position);
                let intended = self
                    .intended_roles
                    .get(&player.id)
                    .copied()
                    .unwrap_or(player.role);
                let effective = if slot_admits_engine_role(&slot, intended) {
                    intended
                } else {
                    engine::PlayerRole::Standard
                };
                (player.id.clone(), player.role, effective)
            })
            .collect();
        for (player_id, current, effective) in roles {
            if current != effective
                && let Err(error) = self
                    .match_state
                    .apply_command(MatchCommand::ChangePlayerRole {
                        side,
                        player_id: player_id.clone(),
                        role: effective,
                    })
            {
                log::warn!("[live_match] formation role for {player_id} was refused: {error}");
            }
        }
    }

    /// Sets the user's own side's shootout order, for a caller that does not name the side.
    pub fn set_own_shootout_order(&mut self, player_ids: Vec<String>) -> Result<(), String> {
        let side = self
            .user_side
            .ok_or_else(|| SHOOTOUT_ORDER_NOT_YOUR_SIDE.to_string())?;
        self.apply_command(MatchCommand::SetShootoutOrder { side, player_ids })
    }

    pub fn is_finished(&self) -> bool {
        self.match_state.is_finished()
    }

    /// The session is built on match day, before the pre-match screen opens, so dials saved
    /// there are handed to the match too. Once it has kicked off, the live commands change them
    /// instead. Only the dials: a role changed in the session is left alone.
    pub fn follow_saved_dials_before_kick_off(&mut self, game: &Game) -> Result<(), String> {
        let Some((side, team)) = self.user_team_before_kick_off(game) else {
            return Ok(());
        };
        for dial in domain_to_engine_tactics(&team.tactics_phase).dials() {
            self.match_state
                .apply_command(MatchCommand::ChangeTacticalDial { side, dial })?;
        }
        Ok(())
    }

    /// The slots the user's team has saved, handed to the match waiting at kick-off: a slot the
    /// manager moved after the match was built. Taken only while the match still plays the formation
    /// the team has (a shape changed in the match is the match's own); the roles the moved slots
    /// admit and the familiarity each starter carries in his slot follow, as for a change of shape.
    pub fn follow_saved_slots_before_kick_off(&mut self, game: &Game) -> Result<(), String> {
        let Some((side, team)) = self.user_team_before_kick_off(game) else {
            return Ok(());
        };
        if self.match_state.team(side).formation != team.formation {
            return Ok(());
        }
        let held = SideSlots {
            slots: team_slots_for(Some(team), &team.formation),
            formation: team.formation.clone(),
        };
        match side {
            Side::Home => self.home_slots = held,
            Side::Away => self.away_slots = held,
        }
        self.sync_slot_roles(side);
        self.normalize_formation_roles(side);
        self.refit_formation_change(side);
        Ok(())
    }

    /// Every role the user's team has saved, handed to the match as a whole: for a save that
    /// rewrites them (a formation, a starting eleven or a tactic reconciles them and can drop a
    /// role). A player whose role is gone returns to `Standard`, and the session stops
    /// remembering it, so a later swap does not bring it back. The same rule as for one player.
    pub fn follow_saved_roles_before_kick_off(&mut self, game: &Game) -> Result<(), String> {
        let Some((_, team)) = self.user_team_before_kick_off(game) else {
            return Ok(());
        };
        let players: HashSet<String> = self
            .saved_roles
            .keys()
            .chain(team.player_roles.keys())
            .cloned()
            .collect();
        for player_id in players {
            self.follow_saved_role_before_kick_off(game, &player_id)?;
        }
        Ok(())
    }

    /// The role saved for one player before kick-off, handed to the match if he starts. It
    /// counts only where the slot he fills in the match admits it, the rule the match was built
    /// by (`turn::squad`): a swap or a change of shape before kick-off moves players in the
    /// session alone, so the saved team's slots no longer describe it. A role either refuses
    /// leaves him on `Standard`. The engine refuses nothing that passed those checks; if it ever
    /// did, the caller logs the error and does not report the save as failed.
    pub fn follow_saved_role_before_kick_off(
        &mut self,
        game: &Game,
        player_id: &str,
    ) -> Result<(), String> {
        let Some((_, team)) = self.user_team_before_kick_off(game) else {
            return Ok(());
        };
        self.follow_team_role_before_kick_off(
            game.career_token,
            &team.id,
            player_id,
            team.player_roles.get(player_id),
        )
    }

    fn intended_role_at(&self, player_id: &str, slot: &DomainPosition) -> engine::PlayerRole {
        let intended = self
            .intended_roles
            .get(player_id)
            .copied()
            .unwrap_or(engine::PlayerRole::Standard);
        if slot_admits_engine_role(slot, intended) {
            intended
        } else {
            engine::PlayerRole::Standard
        }
    }

    fn refit_intended_role_on_the_bench(&mut self, side: Side, player_id: &str) {
        let Some(player) = self.squad_players.get(player_id) else {
            return;
        };
        let role = self.intended_role_at(player_id, &player.natural_position);
        self.match_state.set_bench_role(side, player_id, role);
    }

    /// Hand off a role changed by a transfer, loan or contract termination on either side.
    pub fn follow_team_role_before_kick_off(
        &mut self,
        career_token: u64,
        team_id: &str,
        player_id: &str,
        saved: Option<&DomainPlayerRole>,
    ) -> Result<(), String> {
        if self.match_state.phase() != MatchPhase::PreKickOff || self.career_token != career_token {
            return Ok(());
        }
        let side = if self.home_team_id == team_id {
            Side::Home
        } else if self.away_team_id == team_id {
            Side::Away
        } else {
            return Ok(());
        };
        if self.user_side == Some(side) {
            match saved {
                Some(role) => {
                    self.saved_roles.insert(player_id.to_string(), role.clone());
                }
                None => {
                    self.saved_roles.remove(player_id);
                }
            }
        }
        let intended = saved
            .map(domain_to_engine_role)
            .unwrap_or(engine::PlayerRole::Standard);
        self.intended_roles.insert(player_id.to_string(), intended);
        let Some(slot) = self.slot_of(side, player_id) else {
            self.refit_intended_role_on_the_bench(side, player_id);
            return Ok(());
        };
        let role = self.intended_role_at(player_id, &slot);
        self.match_state
            .apply_command(MatchCommand::ChangePlayerRole {
                side,
                player_id: player_id.to_string(),
                role,
            })
    }

    /// The slot the user's `player_id` fills in the match still waiting at kick-off, with the
    /// career the match belongs to: the position a role saved for him is judged at, which a
    /// pre-match swap can have changed from the saved team's. A bench player is judged at his
    /// natural position. `None` if absent, in play, or not the user's match. The caller reads this
    /// before it takes the game lock, never inside it.
    pub fn user_slot_before_kick_off(&self, player_id: &str) -> Option<(u64, DomainPosition)> {
        if self.match_state.phase() != MatchPhase::PreKickOff {
            return None;
        }
        let side = self.user_side?;
        let position = self.slot_of(side, player_id).or_else(|| {
            self.match_state
                .bench(side)
                .iter()
                .find(|p| p.id == player_id)?;
            Some(self.squad_players.get(player_id)?.natural_position.clone())
        })?;
        Some((self.career_token, position))
    }

    /// Where the user's `player_id` plays in the match waiting at kick-off, with that match's career:
    /// the index of the slot he fills in the eleven (a swap before kick-off may have moved him from
    /// the slot the saved team has him in). None for the index while he is on the bench, and while the
    /// match plays another shape than `team_formation` (a change of shape is the match's own: its
    /// slot indices no longer line up with the saved team's).
    pub fn user_slot_index_before_kick_off(
        &self,
        player_id: &str,
        team_formation: &str,
    ) -> Option<(u64, Option<usize>)> {
        if self.match_state.phase() != MatchPhase::PreKickOff {
            return None;
        }
        let side = self.user_side?;
        let team = self.match_state.team(side);
        if team.formation != team_formation {
            return Some((self.career_token, None));
        }
        let index = team
            .players
            .iter()
            .position(|player| player.id == player_id);
        Some((self.career_token, index))
    }

    /// The user's side and saved team, while this career's match still waits at kick-off.
    fn user_team_before_kick_off<'g>(
        &self,
        game: &'g Game,
    ) -> Option<(Side, &'g domain::team::Team)> {
        if self.match_state.phase() != MatchPhase::PreKickOff
            || self.career_token != game.career_token
        {
            return None;
        }
        let side = self.user_side?;
        let team_id = match side {
            Side::Home => &self.home_team_id,
            Side::Away => &self.away_team_id,
        };
        game.teams
            .iter()
            .find(|team| &team.id == team_id)
            .map(|team| (side, team))
    }

    fn apply_ai_decisions(&mut self) {
        for side in [Side::Home, Side::Away] {
            if self.user_side != Some(side) {
                self.let_the_ai_decide_for(side);
            }
        }
    }

    fn let_the_ai_decide_for(&mut self, side: Side) {
        let profile = match side {
            Side::Home => &self.ai_home,
            Side::Away => &self.ai_away,
        };
        for cmd in ai::ai_decide(&self.match_state, side, profile, &mut self.rng) {
            self.apply_ai_command(side, cmd);
        }
    }

    /// The role each of `swaps` (starter off, bench player on) would leave its substitute with,
    /// made in this order, as `apply_substitution` would leave him, asked without making any: the
    /// engine's answer for each, which meets the state the earlier ones leave, then the
    /// session's own refit (`refit_swapped_in_role`), which restores the role he was meant to
    /// play when the slot admits it. `None` for a swap the substitution would refuse, and for
    /// each after it, since a plan stops at its first refusal.
    pub fn roles_after_substitutions(
        &self,
        side: Side,
        swaps: &[(&str, &str)],
    ) -> Vec<Option<engine::PlayerRole>> {
        let slots = self.slots_of(side);
        self.match_state
            .arrivals_in_order(side, swaps)
            .into_iter()
            .zip(swaps)
            .map(|(arrival, &(_, on))| {
                let arrival = arrival.ok()?;
                // The slot he will stand in is read after his arrival, as `apply_substitution`
                // reads it: a reserve keeper going in goal for an outfielder takes the
                // goalkeeper's slot, not the outfielder's.
                let slot = slots
                    .get(arrival.slot_index)
                    .map(|slot| slot_at_simulated_line(slot, arrival.position));
                Some(match slot {
                    Some(slot) => self.intended_role_at(on, &slot),
                    None => arrival.role,
                })
            })
            .collect()
    }

    fn apply_substitution(&mut self, cmd: MatchCommand) -> Result<(), String> {
        let MatchCommand::Substitute {
            side, player_on_id, ..
        } = &cmd
        else {
            return self.match_state.apply_command(cmd);
        };
        let (side, on) = (*side, player_on_id.clone());
        self.match_state.apply_command(cmd)?;
        if let Some(slot) = self.slot_of(side, &on) {
            self.refit_swapped_in_role(side, &on, &slot);
            // A goalkeeper who relieves an outfielder in goal sends him back to his own slot, and
            // so to the role he has there.
            if slot == DomainPosition::Goalkeeper {
                self.normalize_formation_roles(side);
            }
        }
        Ok(())
    }

    fn apply_ai_command(&mut self, side: Side, cmd: MatchCommand) {
        let slots_changed = matches!(
            cmd,
            MatchCommand::ChangeFormation { .. } | MatchCommand::PutInGoal { .. }
        );
        match self.apply_substitution(cmd) {
            Ok(()) if slots_changed => {
                self.sync_slot_roles(side);
                self.normalize_formation_roles(side);
            }
            Ok(()) => {}
            Err(error) => log::warn!("[live_match] AI command failed: {error}"),
        }
    }

    fn sync_slot_roles(&mut self, side: Side) {
        let slots = self.slots_of(side);
        let team = self.match_state.team(side);
        let lines: Vec<_> = team.players.iter().map(|p| p.position).collect();
        let roles = admitted_roles_for_slots(&slots, &lines);
        self.match_state.set_slot_roles(side, roles);
    }
}

// ---------------------------------------------------------------------------
// Helper: build a LiveMatchSession from the Game state
// ---------------------------------------------------------------------------

/// Make both sides of a fixture in `game.league` fit to kick off: a club short
/// of the squad floor signs free agents first (see
/// [`crate::squad_floor::ready_for_kick_off`]). Every path that plays a club
/// fixture goes through this before building the teams — the unwatched path
/// directly, the player's own matches through [`kick_off_live_match`] — so no
/// match starts with a side that cannot be fielded. The exceptions are a match a loaded save catches
/// up on and one of a season before the career ([`SquadsAtKickOff::AsTheyStand`]): they may sign nobody.
pub(crate) fn prepare_kick_off(
    game: &mut Game,
    fixture_index: usize,
    lookups: Option<&mut MatchdayLookups>,
) {
    if lookups
        .as_deref()
        .is_some_and(|lookups| lookups.squads_at_kick_off() == SquadsAtKickOff::AsTheyStand)
    {
        return;
    }
    let Some((home_team_id, away_team_id)) = game.league.as_ref().and_then(|league| {
        league
            .fixtures
            .get(fixture_index)
            .map(|fixture| (fixture.home_team_id.clone(), fixture.away_team_id.clone()))
    }) else {
        return;
    };
    // Counted together before either club is topped up: a top-up draws on the free agents and on
    // that club's own academy, so it cannot change the other club's seniors.
    let (home_seniors, away_seniors) = match lookups.as_deref() {
        Some(lookups) => (
            crate::squad_floor::senior_counts_among(
                game,
                &home_team_id,
                lookups.club(game, &home_team_id),
            ),
            crate::squad_floor::senior_counts_among(
                game,
                &away_team_id,
                lookups.club(game, &away_team_id),
            ),
        ),
        None => crate::squad_floor::senior_counts_of_two(game, &home_team_id, &away_team_id),
    };
    let brought_in = crate::squad_floor::ready_for_kick_off(game, &home_team_id, home_seniors);
    let brought_in =
        crate::squad_floor::ready_for_kick_off(game, &away_team_id, away_seniors) || brought_in;
    if brought_in && let Some(lookups) = lookups {
        lookups.players_moved(game);
    }
    crate::turn::squad::reconcile_user_starting_xi(game, &home_team_id);
    crate::turn::squad::reconcile_user_starting_xi(game, &away_team_id);
}

/// Kick off a fixture in `game.league` as a live session: both squads made fit
/// to play first, then the session built.
///
/// The entry point for starting a real match. [`create_live_match`] only reads
/// the game, so it cannot sign anyone; calling it directly skips the kick-off
/// top-up, which is only right for a caller that has already done it.
pub fn kick_off_live_match(
    game: &mut Game,
    fixture_index: usize,
    mode: MatchMode,
    allows_extra_time: bool,
) -> Result<LiveMatchSession, String> {
    prepare_kick_off(game, fixture_index, None);
    create_live_match(game, fixture_index, mode, allows_extra_time)
}

/// [`kick_off_live_match`] for a match no one can step into.
fn kick_off_unwatched_match(
    game: &mut Game,
    fixture_index: usize,
    mut lookups: Option<&mut MatchdayLookups>,
) -> Result<LiveMatchSession, String> {
    let allows_extra_time = crate::matchday::fixture_allows_extra_time(game, fixture_index);
    prepare_kick_off(game, fixture_index, lookups.as_deref_mut());
    build_session(
        game,
        fixture_index,
        MatchMode::Instant,
        allows_extra_time,
        lookups.as_deref(),
    )
}

fn starter_ids(team: &TeamData) -> Vec<String> {
    team.players
        .iter()
        .map(|player| player.id.clone())
        .collect()
}

/// The domain players of `team`'s starting eleven, in the team's order, found among the club's.
fn starters_among<'a>(team: &TeamData, club: &[&'a Player]) -> Vec<&'a Player> {
    team.players
        .iter()
        .filter_map(|starter| club.iter().find(|player| player.id == starter.id).copied())
        .collect()
}

/// Create a live match session for a specific fixture.
pub fn create_live_match(
    game: &Game,
    fixture_index: usize,
    mode: MatchMode,
    allows_extra_time: bool,
) -> Result<LiveMatchSession, String> {
    let mut session = build_session(game, fixture_index, mode, allows_extra_time, None)?;
    session.squad_players = [&session.home_team_id, &session.away_team_id]
        .into_iter()
        .flat_map(|team_id| club_players_of(game, None, team_id))
        .map(|player| (player.id.clone(), player.clone()))
        .collect();
    session.league_round_context = crate::matchday::user_league_round_context(game);
    Ok(session)
}

/// The roles the user's team has saved, for the session to remember (`LiveMatchSession::saved_roles`).
fn saved_roles_of(
    game: &Game,
    user_side: Option<Side>,
    home_team_id: &str,
    away_team_id: &str,
) -> HashMap<String, DomainPlayerRole> {
    let Some(side) = user_side else {
        return HashMap::new();
    };
    let team_id = match side {
        Side::Home => home_team_id,
        Side::Away => away_team_id,
    };
    game.teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.player_roles.clone())
        .unwrap_or_default()
}

/// A club's players, found through the matchday lookups when the caller has them.
fn club_players_of<'g>(
    game: &'g Game,
    lookups: Option<&MatchdayLookups>,
    team_id: &str,
) -> Vec<&'g Player> {
    match lookups {
        Some(lookups) => lookups
            .club(game, team_id)
            .iter()
            .map(|&position| &game.players[position])
            .collect(),
        None => crate::match_day_eligibility::club_players(&game.players, team_id),
    }
}

/// The captain and set-piece takers the club has saved.
fn match_roles_of(game: &Game, team_id: &str) -> MatchRoles {
    game.teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.match_roles.clone())
        .unwrap_or_default()
}

/// The side the user manages. Only in a live match: watched as a spectator, or played instantly,
/// nobody would manage it, the screen turns the user's controls off and the AI skips the user's
/// side, so the AI manages both dugouts, as it does for a delegated match (#1211).
fn user_side_of(
    game: &Game,
    mode: MatchMode,
    home_team_id: &str,
    away_team_id: &str,
) -> Option<Side> {
    if mode != MatchMode::Live {
        return None;
    }
    let managed = game.manager.team_id.as_deref()?;
    if managed == home_team_id {
        Some(Side::Home)
    } else if managed == away_team_id {
        Some(Side::Away)
    } else {
        None
    }
}

/// The AI's profile of a club, from its reputation.
fn ai_profile_of(game: &Game, team_id: &str) -> AiProfile {
    let reputation = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.reputation)
        .unwrap_or(500);
    AiProfile {
        reputation,
        experience: (reputation / 10).min(100) as u8,
        personality: derive_personality(reputation, game.manager_of_club(team_id)),
    }
}

/// Takes the slots `team`'s side fields at kick-off (the club's own, a moved slot as the manager
/// moved it) and installs the roles those slots admit on the side. The slots are held with the
/// formation they were taken for (`SideSlots`). `team` is the club's record, or none for a side with
/// no club on file: the formation's own slots then.
fn capture_side_slots(
    team: Option<&domain::team::Team>,
    match_state: &mut LiveMatchState,
    side: Side,
) -> SideSlots {
    let formation = match_state.team(side).formation.clone();
    let slots = team_slots_for(team, &formation);
    let lines: Vec<_> = match_state
        .team(side)
        .players
        .iter()
        .map(|player| player.position)
        .collect();
    match_state.set_slot_roles(side, admitted_roles_for_slots(&slots, &lines));
    SideSlots { formation, slots }
}

/// The session every match is played on, watched or not, without what only a watched one needs:
/// [`create_live_match`] adds that. `lookups` is for a matchday that has already found the clubs with
/// a match soon: where each club's players stand, and who plays again soon.
fn build_session(
    game: &Game,
    fixture_index: usize,
    mode: MatchMode,
    allows_extra_time: bool,
    lookups: Option<&MatchdayLookups>,
) -> Result<LiveMatchSession, String> {
    let league = game.league.as_ref().ok_or(LIVE_MATCH_NO_LEAGUE_ERROR)?;
    let fixture = league
        .fixtures
        .get(fixture_index)
        .ok_or(LIVE_MATCH_FIXTURE_NOT_FOUND_ERROR)?;
    if fixture.status != FixtureStatus::Scheduled {
        return Err(LIVE_MATCH_FIXTURE_NOT_SCHEDULED_ERROR.to_string());
    }

    let home_team_id = fixture.home_team_id.clone();
    let away_team_id = fixture.away_team_id.clone();

    // Each club's players are found once and serve its team, its bench, its set-piece takers and
    // what the board expects of it.
    let (home_club, away_club) = (
        club_players_of(game, lookups, &home_team_id),
        club_players_of(game, lookups, &away_team_id),
    );
    let expected_points =
        crate::board_judgement::expected_for_fixture(game, fixture, (&home_club, &away_club));
    let (home_xi, home_bench) =
        build_team_with_bench_from(game, &home_team_id, &home_club, lookups);
    let (away_xi, away_bench) =
        build_team_with_bench_from(game, &away_team_id, &away_club, lookups);
    let home_starter_ids = starter_ids(&home_xi);
    let away_starter_ids = starter_ids(&away_xi);
    let home_auto_selection = set_piece_takers_among(&starters_among(&home_xi, &home_club));
    let away_auto_selection = set_piece_takers_among(&starters_among(&away_xi, &away_club));

    if [&home_xi, &away_xi]
        .iter()
        .any(|side| !crate::turn::has_enough_to_start(side.players.len()))
    {
        return Err(LIVE_MATCH_EMPTY_SQUAD_ERROR.to_string());
    }

    let mut match_state = LiveMatchState::new(
        home_xi,
        away_xi,
        MatchConfig::default(),
        home_bench,
        away_bench,
        allows_extra_time,
    );
    // Only the managed club's moved slots are played: an AI-run club has the formation's own.
    let club_record = |team_id: &str| {
        game.teams
            .iter()
            .find(|team| team.id == team_id && game.manager.team_id.as_deref() == Some(team_id))
    };
    let home_slots = capture_side_slots(club_record(&home_team_id), &mut match_state, Side::Home);
    let away_slots = capture_side_slots(club_record(&away_team_id), &mut match_state, Side::Away);
    apply_saved_match_roles(
        &mut match_state,
        Side::Home,
        &match_roles_of(game, &home_team_id),
        &home_starter_ids,
        home_auto_selection,
    );
    apply_saved_match_roles(
        &mut match_state,
        Side::Away,
        &match_roles_of(game, &away_team_id),
        &away_starter_ids,
        away_auto_selection,
    );

    // The user manages their side only in a live match. Watched as a spectator, or played
    // instantly, nobody else would: the screen turns the user's controls off and the AI skips
    // the user's side, so the AI manages both dugouts, as it does for a delegated match (#1211).
    let user_side = user_side_of(game, mode, &home_team_id, &away_team_id);

    let (ai_home, ai_away) = (
        ai_profile_of(game, &home_team_id),
        ai_profile_of(game, &away_team_id),
    );

    let saved_roles = saved_roles_of(game, user_side, &home_team_id, &away_team_id);
    let intended_roles = game
        .teams
        .iter()
        .filter(|team| team.id == home_team_id || team.id == away_team_id)
        .flat_map(|team| team.player_roles.iter())
        .map(|(id, role)| (id.clone(), domain_to_engine_role(role)))
        .collect();

    Ok(LiveMatchSession {
        match_state,
        // The clubs tell this match from any other played today, as for a batch match.
        rng: game.rng_today(&format!("match/{home_team_id}/{away_team_id}")),
        mode,
        fixture_index,
        fixture_id: fixture.id.clone(),
        competition_id: league.id.clone(),
        league_round_context: None,
        home_team_id,
        away_team_id,
        user_side,
        ai_home,
        ai_away,
        career_token: game.career_token,
        squad_players: HashMap::new(),
        saved_roles,
        intended_roles,
        home_slots,
        away_slots,
        expected_points,
        injuries: MatchInjuries::at_kick_off(game, &fixture.id, &[&home_club, &away_club]),
    })
}

/// What a fixture nobody watched produced, with the two clubs it belongs to so
/// the caller can apply it without re-reading the fixture.
#[derive(Debug)]
pub struct UnwatchedFixture {
    pub report: MatchReport,
    pub home_team_id: String,
    pub away_team_id: String,
    /// What each side was expected to take, frozen at kick-off (#1509).
    pub expected_points: Option<domain::league::ExpectedPoints>,
}

/// Play a fixture nobody is watching, start to finish.
///
/// The same session the player's own match runs on, with two differences. It has
/// no copies of the squads or the league round, which only a manager on the
/// touchline and the digest after the match read. And no side belongs to the user.
/// `build_session` reads the user's club off `game.manager`, which is the right
/// answer while the player is sitting through the match and exactly the wrong one
/// here: it would leave one dugout empty, and the empty one would always be the
/// player's. A match nobody watches has an AI manager on both touchlines.
///
/// The one way a fixture in `game.league` is played without anyone watching:
/// the matchday loop plays every other fixture of the day through it, and
/// [`crate::matchday::play_user_matchday_with_capture`] the player's own when
/// they delegate. It kicks off through the squad floor's gate
/// (`prepare_kick_off`) and decides extra time by the one predicate,
/// [`crate::matchday::fixture_allows_extra_time`], so no caller can pass the
/// wrong answer (#601). An `Err` is a side nobody could field.
pub fn play_unwatched_fixture(
    game: &mut Game,
    fixture_index: usize,
) -> Result<UnwatchedFixture, String> {
    play_unwatched_fixture_with(game, fixture_index, None)
}

/// [`play_unwatched_fixture`] for a matchday that has already found the clubs with a match soon.
pub(crate) fn play_unwatched_fixture_with(
    game: &mut Game,
    fixture_index: usize,
    lookups: Option<&mut MatchdayLookups>,
) -> Result<UnwatchedFixture, String> {
    let mut session = kick_off_unwatched_match(game, fixture_index, lookups)?;
    session.run_to_completion()?;

    Ok(UnwatchedFixture {
        home_team_id: session.home_team_id.clone(),
        away_team_id: session.away_team_id.clone(),
        expected_points: session.expected_points.clone(),
        report: session.match_state.into_report(),
    })
}

/// Derive an AI personality from reputation and career statistics.
/// - Visionary: high reputation (700+) with substantial matches managed (50+)
/// - Reactive: moderate reputation with a winning record (win rate ≥ 55 %)
/// - Pragmatist: default
fn derive_personality(rep: u32, manager: Option<&Manager>) -> AiPersonality {
    if let Some(manager) = manager {
        let stats = &manager.career_stats;
        let total = stats.matches_managed;
        if rep >= 700 && total >= 50 {
            return AiPersonality::Visionary;
        }
        if total >= 20 {
            let win_rate = stats.wins as f64 / total as f64;
            if win_rate >= 0.55 {
                return AiPersonality::Reactive;
            }
        }
    }

    if rep >= 800 {
        return AiPersonality::Visionary;
    }

    AiPersonality::Pragmatist
}

#[cfg(test)]
mod tests {
    use super::{MatchMode, create_live_match};
    use crate::clock::GameClock;
    use crate::game::Game;
    use chrono::{TimeZone, Utc};
    use domain::league::{Fixture, FixtureStatus, League};
    use domain::manager::Manager;

    #[test]
    fn create_live_match_refuses_completed_fixture_directly() {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "manager".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.league = Some(League {
            id: "league".to_string(),
            fixtures: vec![Fixture {
                id: "already-played".to_string(),
                home_team_id: "home".to_string(),
                away_team_id: "away".to_string(),
                status: FixtureStatus::Completed,
                ..Fixture::default()
            }],
            ..League::default()
        });

        let error = create_live_match(&game, 0, MatchMode::Instant, false)
            .err()
            .expect("the core entry point must reject a completed fixture");
        assert_eq!(error, "be.error.liveMatch.fixtureNotScheduled");
    }
    fn formation_role_fixture() -> super::LiveMatchSession {
        use domain::player::{Player, PlayerAttributes, Position};
        use domain::team::{PlayerRole, Team};
        let attrs: PlayerAttributes = serde_json::from_value(serde_json::json!({
            "pace": 65, "stamina": 65, "strength": 65, "agility": 65, "passing": 65,
            "shooting": 65, "tackling": 65, "dribbling": 65, "defending": 65,
            "positioning": 65, "vision": 65, "decisions": 65, "composure": 65,
            "aggression": 65, "teamwork": 65, "leadership": 65, "handling": 65,
            "reflexes": 65, "aerial": 65
        }))
        .unwrap();
        let positions = [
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
        let mut teams = Vec::new();
        let mut players = Vec::new();
        for id in ["home", "away"] {
            let mut team = Team::new(
                id.into(),
                id.into(),
                id.into(),
                "GB".into(),
                "City".into(),
                "Ground".into(),
                10000,
            );
            for (index, position) in positions.iter().enumerate() {
                let player_id = format!("{id}-{index}");
                let mut player = Player::new(
                    player_id.clone(),
                    player_id.clone(),
                    player_id.clone(),
                    "1995-01-01".into(),
                    "GB".into(),
                    position.clone(),
                    attrs.clone(),
                );
                player.team_id = Some(id.into());
                if id == "away" && index == 6 {
                    player.attributes.pace = 99;
                    player.attributes.dribbling = 99;
                    player.attributes.shooting = 99;
                }
                team.starting_xi_ids.push(player_id);
                players.push(player);
            }
            if id == "away" {
                let mut reserve = Player::new(
                    "away-reserve".into(),
                    "Reserve".into(),
                    "Reserve".into(),
                    "1995-01-01".into(),
                    "GB".into(),
                    Position::Forward,
                    attrs.clone(),
                );
                reserve.team_id = Some(id.into());
                team.player_roles
                    .insert(reserve.id.clone(), PlayerRole::AttackingFB);
                players.push(reserve);
                let mut reserve_keeper = Player::new(
                    "away-keeper-reserve".into(),
                    "Keeper".into(),
                    "Keeper".into(),
                    "1995-01-01".into(),
                    "GB".into(),
                    Position::Goalkeeper,
                    attrs.clone(),
                );
                reserve_keeper.team_id = Some(id.into());
                team.player_roles
                    .insert(reserve_keeper.id.clone(), PlayerRole::SweeperKeeper);
                players.push(reserve_keeper);
            }
            teams.push(team);
        }
        teams[1]
            .player_roles
            .insert("away-4".into(), PlayerRole::AttackingFB);
        teams[1]
            .player_roles
            .insert("away-6".into(), PlayerRole::BoxToBox);
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr".into(),
            "Test".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "GB".into(),
        );
        manager.hire("away".into());
        let mut game = Game::new(clock, manager, teams, players, vec![], vec![]);
        game.league = Some(League {
            fixtures: vec![Fixture {
                id: "fixture".into(),
                home_team_id: "home".into(),
                away_team_id: "away".into(),
                status: FixtureStatus::Scheduled,
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut session = create_live_match(&game, 0, MatchMode::Live, false).unwrap();
        session.user_side = Some(engine::Side::Home);
        session
    }

    fn sent_off_keeper_substitution_fixture() -> (super::LiveMatchSession, String) {
        let mut session = formation_role_fixture();
        assert_eq!(
            session
                .match_state
                .bench(engine::Side::Away)
                .iter()
                .find(|p| p.id == "away-keeper-reserve")
                .unwrap()
                .role,
            engine::PlayerRole::SweeperKeeper
        );
        session.step().unwrap();
        let keeper = session.match_state.team(engine::Side::Away).players[0]
            .id
            .clone();
        let left_back = session.match_state.team(engine::Side::Away).players[1]
            .id
            .clone();
        session.match_state.test_send_off(&keeper);
        (session, left_back)
    }

    fn assert_substitute_keeper_role(session: &super::LiveMatchSession) {
        let keeper = session
            .match_state
            .team(engine::Side::Away)
            .players
            .iter()
            .find(|p| p.id == "away-keeper-reserve")
            .unwrap();
        assert_eq!(keeper.position, engine::Position::Goalkeeper);
        assert_eq!(keeper.role, engine::PlayerRole::SweeperKeeper);
    }

    /// Given a sent-off keeper, when the user substitutes a reserve keeper for a left-back,
    /// then the substitute keeps his saved goalkeeper role.
    #[test]
    fn a_user_substitute_keeper_keeps_his_role_after_a_sending_off() {
        let (mut session, left_back) = sent_off_keeper_substitution_fixture();
        session.user_side = Some(engine::Side::Away);
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Away,
                player_off_id: left_back,
                player_on_id: "away-keeper-reserve".into(),
            })
            .unwrap();
        assert_substitute_keeper_role(&session);
    }

    /// Given a sent-off keeper, when the AI substitutes a reserve keeper for a left-back,
    /// then the substitute keeps his saved goalkeeper role.
    #[test]
    fn an_ai_substitute_keeper_keeps_his_role_after_a_sending_off() {
        let (mut session, left_back) = sent_off_keeper_substitution_fixture();
        session.apply_ai_command(
            engine::Side::Away,
            engine::MatchCommand::Substitute {
                side: engine::Side::Away,
                player_off_id: left_back,
                player_on_id: "away-keeper-reserve".into(),
            },
        );
        assert_substitute_keeper_role(&session);
    }

    /// Given a live match the user leaves with his own goal empty, in play or at half-time,
    /// When the rest of it is played out without him,
    /// Then the computer fills the goal first, with the reserve keeper, and the match is played to
    ///      its end.
    #[test]
    fn a_match_left_with_an_empty_goal_is_played_out() {
        use engine::{MatchPhase, Side};
        for phase in [MatchPhase::FirstHalf, MatchPhase::HalfTime] {
            let mut session = formation_role_fixture();
            session.user_side = Some(Side::Away);
            session.step().unwrap();
            session.match_state.test_set_phase(phase);
            let keeper = session.match_state.team(Side::Away).players[0].id.clone();
            session.match_state.test_send_off(&keeper);

            session.play_out_unmanaged().unwrap();

            assert!(session.is_finished(), "{phase:?}");
            let reserve_came_on = session
                .match_state
                .snapshot()
                .substitutions
                .iter()
                .any(|change| change.player_on_id == "away-keeper-reserve");
            assert!(reserve_came_on, "{phase:?}");
        }
    }

    /// Given a live match whose user has lost his goalkeeper, with a reserve keeper on the bench,
    /// When the match is asked to go on before anybody is in goal, and again once somebody is,
    /// Then it is refused first, with nobody moved or brought on for him, and then plays.
    #[test]
    fn the_users_empty_goal_is_his_to_fill() {
        use engine::Side;
        let mut session = formation_role_fixture();
        session.user_side = Some(Side::Away);
        session.step().unwrap();
        let keeper = session.match_state.team(Side::Away).players[0].id.clone();
        session.match_state.take_off_injured(Side::Away, &keeper);
        let before = session.snapshot();

        let refused = session.step_many(10).unwrap_err();

        assert_eq!(refused, "be.error.liveMatch.noKeeper");
        let after = session.snapshot();
        assert!(after.away_needs_keeper);
        assert_eq!(after.current_minute, before.current_minute);
        assert!(after.substitutions.is_empty());
        assert_eq!(after.away_team.players[0].id, keeper);

        let order = session.match_state.order_a_stand_in(Side::Away).unwrap();
        session.apply_command(order).unwrap();
        assert!(!session.step_many(10).unwrap().is_empty());
    }

    /// A live match in which every foul is in the box and gives a penalty and a red card, played
    /// until the user's goalkeeper, away, is sent off; and the minutes of the last call.
    fn stopped_for_the_users_goalkeeper() -> (super::LiveMatchSession, Vec<engine::MinuteResult>) {
        use engine::{LiveMatchState, MatchConfig, Side};
        use rand::SeedableRng;
        for seed in 0..1_000 {
            let mut session = formation_role_fixture();
            session.user_side = Some(Side::Away);
            session.rng = super::ChaCha12Rng::seed_from_u64(seed);
            let built = &session.match_state;
            session.match_state = LiveMatchState::new(
                built.team(Side::Home).clone(),
                built.team(Side::Away).clone(),
                MatchConfig {
                    foul_probability: 0.0,
                    penalty_probability: 1.0,
                    yellow_card_probability: 10.0,
                    red_card_probability: 1.0,
                    ..MatchConfig::default()
                },
                built.bench(Side::Home).to_vec(),
                built.bench(Side::Away).to_vec(),
                false,
            );
            while !session.is_finished() {
                let minutes = session.step_many(90).unwrap();
                if session.match_state.needs_a_keeper(Side::Away) {
                    return (session, minutes);
                }
            }
        }
        panic!("the user's goalkeeper was never sent off");
    }

    /// Given a live match whose user's goalkeeper is sent off for a penalty,
    /// When the match is asked to go on before anybody is in goal, and again once somebody is,
    /// Then it has stopped for him with the penalty waiting, it is refused first with the penalty
    ///      still waiting, and then the next minute is the kick.
    #[test]
    fn the_users_match_waits_for_a_goalkeeper_and_then_plays_the_penalty() {
        use engine::{EventType, Side};
        let (mut session, minutes) = stopped_for_the_users_goalkeeper();
        let stop = minutes.last().unwrap();
        let keeper = session.match_state.team(Side::Away).players[0].id.clone();
        assert_eq!(
            lost(stop),
            [(engine::IncidentKind::SentOff, keeper.as_str())]
        );
        assert_eq!(session.snapshot().penalty_to_take, Some(Side::Home));

        let refused = session.step_many(10).unwrap_err();
        assert_eq!(refused, "be.error.liveMatch.noKeeper");
        assert_eq!(session.snapshot().penalty_to_take, Some(Side::Home));

        let order = session.match_state.order_a_stand_in(Side::Away).unwrap();
        session.apply_command(order).unwrap();
        let next = session.step().unwrap();

        assert_eq!(next.minute, stop.minute + 1);
        let kicks: Vec<Side> = next
            .events
            .iter()
            .filter(|event| {
                matches!(
                    event.event_type,
                    EventType::PenaltyGoal | EventType::PenaltyMiss
                )
            })
            .map(|event| event.side)
            .collect();
        assert_eq!(kicks, [Side::Home]);
        assert_eq!(session.snapshot().penalty_to_take, None);
    }

    /// `side` with seven players on the pitch, one of whom an injury in this match would take off:
    /// his id.
    fn leave_seven_with_one_to_be_hurt(
        session: &mut super::LiveMatchSession,
        side: engine::Side,
    ) -> String {
        let eleven: Vec<String> = session
            .match_state
            .team(side)
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect();
        let hurt = eleven
            .iter()
            .find(|id| session.injuries.end_the_match_of(id))
            .expect("one of eleven is badly hurt")
            .clone();
        for id in eleven.iter().filter(|id| **id != hurt).take(4) {
            session.match_state.test_send_off(id);
        }
        hurt
    }

    /// The minute in which each of `hurt` was injured, as the engine reports it.
    fn minute_hurting(
        session: &super::LiveMatchSession,
        hurt: &[(engine::Side, &str)],
    ) -> engine::MinuteResult {
        let snapshot = session.match_state.snapshot();
        engine::MinuteResult {
            minute: snapshot.current_minute,
            phase: snapshot.phase,
            events: hurt
                .iter()
                .map(|(side, id)| {
                    engine::MatchEvent::new(
                        snapshot.current_minute,
                        engine::EventType::Injury,
                        *side,
                        engine::Zone::Midfield,
                    )
                    .with_player(id)
                })
                .collect(),
            home_score: snapshot.home_score,
            away_score: snapshot.away_score,
            possession: snapshot.possession,
            ball_zone: snapshot.ball_zone,
            is_finished: false,
            incidents: Vec::new(),
        }
    }

    fn event_types(minute: &engine::MinuteResult) -> Vec<(engine::EventType, engine::Side)> {
        minute
            .events
            .iter()
            .map(|event| (event.event_type.clone(), event.side))
            .collect()
    }

    /// Given a side with seven left, and a bench and substitutions to use,
    /// When one of the seven is badly hurt,
    /// Then that minute is the last: its events end with the match abandoned, and the other side
    ///      has won 3-0.
    #[test]
    fn an_injury_that_leaves_six_ends_the_match_in_that_minute() {
        use engine::{EventType, Side};
        let mut session = formation_role_fixture();
        session.step().unwrap();
        let hurt = leave_seven_with_one_to_be_hurt(&mut session, Side::Away);
        assert!(!session.match_state.bench(Side::Away).is_empty());
        let minute = minute_hurting(&session, &[(Side::Away, &hurt)]);

        let last = session.end_the_minute(minute);

        assert_eq!(
            event_types(&last),
            [
                (EventType::Injury, Side::Away),
                (EventType::MatchAbandoned, Side::Away)
            ]
        );
        assert!(last.is_finished && session.match_state.is_finished());
        assert_eq!((last.home_score, last.away_score), (3, 0));
    }

    /// Who was lost in `minute`, and how.
    fn lost(minute: &engine::MinuteResult) -> Vec<(engine::IncidentKind, &str)> {
        minute
            .incidents
            .iter()
            .map(|incident| (incident.kind, incident.player_id.as_str()))
            .collect()
    }

    /// The first of `side`'s players an injury in this match takes off, and the first it does not.
    fn badly_and_slightly_hurt(
        session: &super::LiveMatchSession,
        side: engine::Side,
    ) -> (String, String) {
        let players = session.match_state.team(side).players.iter();
        let (badly, slightly): (Vec<String>, Vec<String>) = players
            .map(|player| player.id.clone())
            .partition(|id| session.injuries.end_the_match_of(id));
        (badly[0].clone(), slightly[0].clone())
    }

    /// Given a live match the user manages at home,
    /// When in one minute a player of his is badly hurt twice over, another takes a knock, a third
    ///      is sent off and one of the other side is badly hurt,
    /// Then the minute reports the injured one and then the man sent off, each once, and nobody
    ///      else.
    #[test]
    fn a_minute_reports_everyone_the_managers_side_lost() {
        use engine::{EventType, IncidentKind, Side};
        let mut session = formation_role_fixture();
        session.user_side = Some(Side::Home);
        session.step().unwrap();
        let (badly, slightly) = badly_and_slightly_hurt(&session, Side::Home);
        let (theirs, _) = badly_and_slightly_hurt(&session, Side::Away);
        let hurt = [
            (Side::Home, badly.as_str()),
            (Side::Away, theirs.as_str()),
            (Side::Home, badly.as_str()),
            (Side::Home, slightly.as_str()),
        ];
        let mut minute = minute_hurting(&session, &hurt);
        let players = &session.match_state.team(Side::Home).players;
        let dismissed = players
            .iter()
            .map(|player| player.id.clone())
            .find(|id| *id != badly && *id != slightly)
            .unwrap();
        session.match_state.test_send_off(&dismissed);
        minute.events.push(
            engine::MatchEvent::new(1, EventType::RedCard, Side::Home, engine::Zone::Midfield)
                .with_player(&dismissed),
        );

        let minute = session.end_the_minute(minute);

        assert_eq!(
            lost(&minute),
            [
                (IncidentKind::SeriousInjury, badly.as_str()),
                (IncidentKind::SentOff, dismissed.as_str()),
            ]
        );
    }

    /// Given a match the user manages that full time has decided, or that is abandoned in that
    ///       minute, or one he only watches,
    /// When a player of his side is badly hurt,
    /// Then the minute reports nobody: there is nothing for him to do about it.
    #[test]
    fn a_minute_reports_nobody_when_the_manager_has_nothing_to_decide() {
        use engine::{MatchPhase, Side};
        for case in ["decided", "abandoned", "watched"] {
            let mut session = formation_role_fixture();
            session.user_side = (case != "watched").then_some(Side::Home);
            session.step().unwrap();
            let hurt = if case == "abandoned" {
                leave_seven_with_one_to_be_hurt(&mut session, Side::Home)
            } else {
                badly_and_slightly_hurt(&session, Side::Home).0
            };
            if case == "decided" {
                session.match_state.test_set_phase(MatchPhase::FullTime);
            }
            let minute = minute_hurting(&session, &[(Side::Home, &hurt)]);

            let minute = session.end_the_minute(minute);

            assert!(session.match_state.went_off_injured(&hurt), "{case}");
            assert!(lost(&minute).is_empty(), "{case}");
        }
    }

    /// Given two sides with seven left each,
    /// When a player of each is badly hurt in the same minute,
    /// Then they are judged together: both fell short, and nobody is given the win.
    #[test]
    fn two_sides_short_in_one_minute_are_judged_together() {
        use engine::{EventType, Side};
        let mut session = formation_role_fixture();
        session.step().unwrap();
        let home = leave_seven_with_one_to_be_hurt(&mut session, Side::Home);
        let away = leave_seven_with_one_to_be_hurt(&mut session, Side::Away);
        let minute = minute_hurting(&session, &[(Side::Home, &home), (Side::Away, &away)]);

        let last = session.end_the_minute(minute);

        assert_eq!(
            event_types(&last)[2..],
            [
                (EventType::MatchAbandoned, Side::Home),
                (EventType::MatchAbandoned, Side::Away)
            ]
        );
        assert_eq!((last.home_score, last.away_score), (0, 0));
    }

    /// Given a live match whose away side is reduced to six,
    /// When the rest of it is asked for, however it is asked for,
    /// Then it ends there and the report says 3-0.
    #[test]
    fn a_match_stepped_or_run_to_its_end_stops_when_a_side_is_short() {
        type Play = fn(&mut super::LiveMatchSession) -> Result<Vec<engine::MinuteResult>, String>;
        let ways: [(&str, Play); 3] = [
            ("stepped", |session| session.step_many(20)),
            ("run to its end", super::LiveMatchSession::run_to_completion),
            ("left", super::LiveMatchSession::play_out_unmanaged),
        ];
        for (way, play) in ways {
            let mut session = formation_role_fixture();
            session.step().unwrap();
            for player in ["away-1", "away-2", "away-3", "away-9", "away-10"] {
                session.match_state.test_send_off(player);
            }

            let minutes = play(&mut session).unwrap();

            assert_eq!(minutes.len(), 1, "{way}");
            assert!(minutes[0].is_finished, "{way}");
            let report = session.match_state.into_report();
            assert_eq!((report.home_goals, report.away_goals), (3, 0), "{way}");
        }
    }

    /// Given the user's goalkeeper off injured and a full-back on an attacking role,
    /// When the full-back goes in goal and the reserve keeper then comes on for the injured one,
    /// Then the full-back is on the Standard role in goal, and has his own again at the back.
    #[test]
    fn a_full_back_gets_his_role_back_when_he_leaves_the_goal() {
        use engine::{MatchCommand, Side};
        let mut session = formation_role_fixture();
        session.user_side = Some(Side::Away);
        session.step().unwrap();
        let full_back = |session: &super::LiveMatchSession| {
            let players = &session.match_state.team(Side::Away).players;
            let found = players.iter().find(|player| player.id == "away-4").unwrap();
            (found.position, found.role)
        };
        let at_the_back = (engine::Position::Defender, engine::PlayerRole::AttackingFB);
        assert_eq!(full_back(&session), at_the_back);
        let keeper = session.match_state.team(Side::Away).players[0].id.clone();
        assert!(session.match_state.take_off_injured(Side::Away, &keeper));

        session
            .apply_command(MatchCommand::PutInGoal {
                side: Side::Away,
                player_id: "away-4".into(),
            })
            .unwrap();

        assert_eq!(
            full_back(&session),
            (engine::Position::Goalkeeper, engine::PlayerRole::Standard)
        );
        session
            .apply_command(MatchCommand::Substitute {
                side: Side::Away,
                player_off_id: keeper,
                player_on_id: "away-keeper-reserve".into(),
            })
            .unwrap();
        assert_eq!(full_back(&session), at_the_back);
        assert_substitute_keeper_role(&session);
    }

    /// Given an AI reserve whose full-back role is suppressed on the bench, when the AI brings
    /// him into a compatible slot, then he plays his intended role.
    #[test]
    fn an_ai_substitute_recovers_his_admitted_intended_role() {
        let mut session = formation_role_fixture();
        assert_eq!(
            session
                .match_state
                .bench(engine::Side::Away)
                .iter()
                .find(|p| p.id == "away-reserve")
                .unwrap()
                .role,
            engine::PlayerRole::Standard
        );
        let off = session.match_state.team(engine::Side::Away).players[4]
            .id
            .clone();
        session.step().unwrap();
        session.apply_ai_command(
            engine::Side::Away,
            engine::MatchCommand::Substitute {
                side: engine::Side::Away,
                player_off_id: off,
                player_on_id: "away-reserve".into(),
            },
        );
        assert_eq!(
            session
                .match_state
                .team(engine::Side::Away)
                .players
                .iter()
                .find(|p| p.id == "away-reserve")
                .unwrap()
                .role,
            engine::PlayerRole::AttackingFB
        );
    }

    /// Given an AI full-back after kick-off, when the AI changes to a back five, then his
    /// centre-back slot suppresses his full-back role.
    #[test]
    fn an_ai_formation_change_during_play_normalises_a_starters_role() {
        use engine::{MatchCommand, Side};
        let mut session = formation_role_fixture();
        let role = |session: &super::LiveMatchSession| {
            session
                .match_state
                .team(Side::Away)
                .players
                .iter()
                .find(|p| p.id == "away-4")
                .unwrap()
                .role
        };
        assert_eq!(role(&session), engine::PlayerRole::AttackingFB);
        session.step().unwrap();
        assert_ne!(session.match_state.phase(), engine::MatchPhase::PreKickOff);
        session.apply_ai_command(
            Side::Away,
            MatchCommand::ChangeFormation {
                side: Side::Away,
                formation: "5-3-2".into(),
            },
        );
        assert_eq!(role(&session), engine::PlayerRole::Standard);
        session.apply_ai_command(
            Side::Away,
            MatchCommand::ChangeFormation {
                side: Side::Away,
                formation: "4-4-2".into(),
            },
        );
        assert_eq!(role(&session), engine::PlayerRole::AttackingFB);
    }
    /// Given an AI midfielder with a role invalid in the forward slot, when its real decision
    /// loop changes shape at the hour, then the new slot admits his effective role.
    #[test]
    fn an_ai_decision_loop_normalises_the_role_after_a_formation_change() {
        use engine::ai::AiPersonality;
        use engine::{PlayerRole, Position, Side};
        let mut session = formation_role_fixture();
        session.ai_away.personality = AiPersonality::Visionary;
        session.ai_away.experience = 100;
        for _ in 0..130 {
            if session.match_state.minute() >= 60 {
                break;
            }
            for side in [Side::Home, Side::Away] {
                if let Some(order) = session.match_state.order_a_stand_in(side) {
                    session.match_state.apply_command(order).unwrap();
                }
            }
            session.match_state.step_minute(&mut session.rng).unwrap();
        }
        assert_eq!(session.match_state.minute(), 60);
        session.match_state.test_set_score(1, 0);
        let before = session
            .match_state
            .team(Side::Away)
            .players
            .iter()
            .find(|p| p.id == "away-6")
            .unwrap();
        assert_eq!(before.role, PlayerRole::BoxToBox);
        assert_eq!(before.position, Position::Midfielder);
        session.apply_ai_decisions();
        let team = session.match_state.team(Side::Away);
        assert_eq!(team.formation, "4-3-3");
        let index = team.players.iter().position(|p| p.id == "away-6").unwrap();
        assert_eq!(team.players[index].position, Position::Forward);
        let slot = crate::player_rating::formation_slots(&team.formation)[index].clone();
        assert!(!slot.admits_role(&domain::team::PlayerRole::BoxToBox));
        assert_eq!(team.players[index].role, PlayerRole::Standard);
        assert!(slot.admits_role(&domain::team::PlayerRole::Standard));
    }

    /// A match stepped to half-time, with the user's side the home side (`user_side`).
    fn at_half_time() -> super::LiveMatchSession {
        let mut session = formation_role_fixture();
        let mut guard = 0;
        while session.match_state.phase() != engine::MatchPhase::HalfTime {
            if let Some(order) = session.match_state.order_a_stand_in(engine::Side::Home) {
                session.apply_command(order).unwrap();
            }
            session.step_many(60).unwrap();
            guard += 1;
            assert!(guard < 5, "the match never reached half-time");
        }
        session
    }

    fn home_eleven_ids(session: &super::LiveMatchSession) -> Vec<String> {
        session
            .match_state
            .team(engine::Side::Home)
            .players
            .iter()
            .map(|p| p.id.clone())
            .collect()
    }

    /// Given a match at half-time and the user's players' new morale from a team talk
    /// When the morale is handed to the session
    /// Then each of them carries the factor that morale gives, and the opponent's players are
    ///      untouched
    #[test]
    fn a_talk_reaches_the_users_players_and_only_them() {
        let mut session = at_half_time();
        let away_before: Vec<f64> = session
            .match_state
            .team(engine::Side::Away)
            .players
            .iter()
            .map(|p| p.morale_factor)
            .collect();
        let morales: Vec<(String, u8)> = home_eleven_ids(&session)
            .into_iter()
            .map(|id| (id, 20))
            .collect();

        let reached = session.refit_morale(&morales);

        assert_eq!(reached, 11);
        for player in &session.match_state.team(engine::Side::Home).players {
            assert_eq!(player.morale_factor, crate::turn::squad::morale_factor(20));
        }
        let away_after: Vec<f64> = session
            .match_state
            .team(engine::Side::Away)
            .players
            .iter()
            .map(|p| p.morale_factor)
            .collect();
        assert_eq!(away_after, away_before);
    }

    /// Given a talk that moved the whole club's morale, including players who are not in the match
    /// When the morale is handed to the session
    /// Then the players in the match are refitted and the others are skipped without a fault
    #[test]
    fn a_player_who_is_not_in_the_match_is_skipped() {
        let mut session = at_half_time();
        let mut morales: Vec<(String, u8)> = vec![("not-in-the-match".to_string(), 90)];
        morales.push((home_eleven_ids(&session)[3].clone(), 90));

        let reached = session.refit_morale(&morales);

        assert_eq!(reached, 1);
    }

    /// Given a match nobody manages (no user side)
    /// When morale is handed to it
    /// Then nobody is refitted
    #[test]
    fn a_match_nobody_manages_takes_no_morale() {
        let mut session = at_half_time();
        session.user_side = None;
        let morales: Vec<(String, u8)> = home_eleven_ids(&session)
            .into_iter()
            .map(|id| (id, 0))
            .collect();

        assert_eq!(session.refit_morale(&morales), 0);
    }

    /// Given two identical matches at half-time, one whose users' players are lifted to the top
    ///       of the morale scale by a talk and one whose players are dropped to the bottom
    /// When both are played out
    /// Then the second halves differ: the talk can change the second half (#1213). The talk's own
    ///      effect is at most 0.72% a player; the two extremes are used here so that one seed
    ///      shows a difference.
    #[test]
    fn two_identical_second_halves_differ_when_one_side_took_a_talk() {
        let play_second_half = |morale: u8| {
            let mut session = at_half_time();
            let morales: Vec<(String, u8)> = home_eleven_ids(&session)
                .into_iter()
                .map(|id| (id, morale))
                .collect();
            session.refit_morale(&morales);
            format!("{:?}", session.run_to_completion().unwrap())
        };

        assert_ne!(play_second_half(100), play_second_half(0));
    }

    /// Given the same half-time and no talk at all (every factor as kick-off built it)
    /// When the second half is played twice
    /// Then it is the same: nothing here is random between two runs of one seed
    #[test]
    fn a_second_half_without_a_talk_is_reproducible() {
        let play = || {
            let mut session = at_half_time();
            format!("{:?}", session.run_to_completion().unwrap())
        };

        assert_eq!(play(), play());
    }

    mod prepared_at_kick_off {
        use std::collections::HashMap;

        use super::super::{
            LiveMatchSession, MatchMode, kick_off_live_match, kick_off_unwatched_match,
        };
        use crate::game::Game;
        use crate::player_rating::formation_slots;
        use crate::test_support::{
            club_in_442, game_with_user_at_user, rated_player, squad_of_fifteen,
        };
        use crate::turn::squad::line_familiarity;
        use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League};
        use domain::player::{Injury, Position};
        use engine::{MatchCommand, Side};

        /// The entry of `line_familiarity` the midfield reads.
        const MIDFIELD: usize = 2;

        const CAN_PLAY: f64 = 1.0 - 0.10 / 3.0;
        const OUT_OF_POSITION: f64 = 0.90;

        /// Round 3 of the user's league, its natural 4-4-2 at home to "away" today. On its bench is a
        /// right-back who can also play right midfield.
        fn the_users_league_match() -> Game {
            let mut user = club_in_442("user");
            user.starting_xi_ids = (0..11).map(|slot| format!("user-xi{slot}")).collect();
            let mut full_back = rated_player("user-full-back", "user", Position::RightBack, 60);
            full_back.alternate_positions = vec![Position::RightMidfielder];
            let mut players = squad_of_fifteen("user");
            players.push(full_back);
            players.extend(squad_of_fifteen("away"));
            let mut game = game_with_user_at_user(vec![user, club_in_442("away")], players);
            let mut league = League::new(
                "league".to_string(),
                "League".to_string(),
                2026,
                &["user".to_string(), "away".to_string()],
            );
            league.fixtures = vec![Fixture {
                id: "match".to_string(),
                competition_id: "league".to_string(),
                matchday: 3,
                date: game.clock.today().to_iso(),
                home_team_id: "user".to_string(),
                away_team_id: "away".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                ..Fixture::default()
            }];
            game.competitions = vec![league.clone()];
            game.league = Some(league);
            game
        }

        fn waiting_at_kick_off(game: &mut Game) -> LiveMatchSession {
            kick_off_live_match(game, 0, MatchMode::Live, false).expect("the match kicks off")
        }

        /// Given a round of the user's league
        /// When a match of it that nobody watches kicks off
        /// Then it carries no copy of the two squads and none of the league's table
        #[test]
        fn a_match_nobody_watches_copies_neither_the_squads_nor_the_table() {
            let mut game = the_users_league_match();

            let session = kick_off_unwatched_match(&mut game, 0, None).expect("it kicks off");

            assert!(session.squad_players.is_empty());
            assert!(session.league_round_context.is_none());
        }

        /// Given a round of the user's league
        /// When the manager's own match kicks off to be watched
        /// Then it carries every player of both clubs and the league's round, as the screens need
        #[test]
        fn a_watched_match_keeps_both_squads_and_the_league_round() {
            let mut game = the_users_league_match();

            let session = waiting_at_kick_off(&mut game);

            assert_eq!(session.squad_players.len(), game.players.len());
            let round = session.league_round_context.expect("the league's round");
            assert_eq!(round.matchday, 3);
            assert_eq!(round.previous_standings.len(), 2);
        }

        /// What each of the user's players in the match plays at in each line.
        fn familiarity(session: &LiveMatchSession) -> HashMap<String, [f64; 4]> {
            let starters = session.match_state.team(Side::Home).players.iter();
            starters
                .chain(session.match_state.bench(Side::Home).iter())
                .map(|player| (player.id.clone(), player.line_familiarity))
                .collect()
        }

        /// Given a match waiting at kick-off, and a right-back on the bench who can play right midfield
        /// When the manager swaps him in for a central midfielder
        /// Then he plays midfield out of position, and no longer at the right midfielder's figure he
        ///      had on the bench
        #[test]
        fn a_swap_before_kick_off_still_fits_the_newcomer_to_his_slot() {
            let mut game = the_users_league_match();
            let mut session = waiting_at_kick_off(&mut game);
            let on_the_bench = familiarity(&session)["user-full-back"][MIDFIELD];
            assert!((on_the_bench - CAN_PLAY).abs() < 1e-12, "{on_the_bench}");

            session
                .apply_command(MatchCommand::PreMatchSwap {
                    side: Side::Home,
                    player_off_id: "user-xi6".to_string(),
                    player_on_id: "user-full-back".to_string(),
                })
                .expect("the swap is valid");

            let in_the_slot = familiarity(&session)["user-full-back"][MIDFIELD];
            assert!(
                (in_the_slot - OUT_OF_POSITION).abs() < 1e-12,
                "{in_the_slot}"
            );
        }

        /// The user's match, whose manager has his left centre midfielder (slot 6) play as a
        /// defensive midfielder.
        fn with_a_moved_midfielder() -> Game {
            let mut game = the_users_league_match();
            let mut slots = formation_slots("4-4-2");
            slots[6] = Position::DefensiveMidfielder;
            game.teams[0].slot_positions = slots;
            game
        }

        /// Given a match of a manager who moved a centre midfielder to defensive midfield
        /// When it waits at kick-off, and when somebody comes on for that player in play
        /// Then the snapshot has him, and then his substitute, as a defensive midfielder
        #[test]
        fn the_snapshot_names_a_moved_slot_before_the_match_and_after_a_substitution() {
            let mut game = with_a_moved_midfielder();
            let mut session = waiting_at_kick_off(&mut game);

            let waiting = session.snapshot().home_slot_positions;
            assert_eq!(waiting["user-xi6"], "DefensiveMidfielder");
            assert_eq!(waiting["user-xi7"], "CentralMidfielder");
            assert_eq!(waiting.len(), 11);

            session.step().expect("the match kicks off");
            session
                .apply_command(MatchCommand::Substitute {
                    side: Side::Home,
                    player_off_id: "user-xi6".to_string(),
                    player_on_id: "user-full-back".to_string(),
                })
                .expect("the substitution is valid");

            let in_play = session.snapshot().home_slot_positions;
            assert_eq!(in_play["user-full-back"], "DefensiveMidfielder");
            assert!(!in_play.contains_key("user-xi6"));
        }

        /// Given the same match in play
        /// When the manager changes to a 4-3-3 and back to the 4-4-2
        /// Then each time every starter plays his slot of the new shape, and the move is gone
        #[test]
        fn the_snapshot_names_the_new_shapes_slots_after_a_change_in_play() {
            let mut game = with_a_moved_midfielder();
            let mut session = waiting_at_kick_off(&mut game);
            session.step().expect("the match kicks off");

            for shape in ["4-3-3", "4-4-2"] {
                session
                    .apply_command(MatchCommand::ChangeFormation {
                        side: Side::Home,
                        formation: shape.to_string(),
                    })
                    .expect("the shape is valid");

                let snapshot = session.snapshot();
                for (starter, slot) in snapshot
                    .home_team
                    .players
                    .iter()
                    .zip(formation_slots(shape))
                {
                    assert_eq!(
                        snapshot.home_slot_positions[&starter.id],
                        format!("{slot:?}"),
                        "{} in the {shape}",
                        starter.id
                    );
                }
            }
        }

        /// Given an opponent whose club still holds a move from a manager who has left
        /// When the match waits at kick-off
        /// Then the snapshot has the opponent in its formation's own slots, which are what it plays
        #[test]
        fn the_snapshot_names_the_slots_the_opponent_plays() {
            let mut game = the_users_league_match();
            let mut slots = formation_slots("4-4-2");
            slots[6] = Position::DefensiveMidfielder;
            game.teams[1].slot_positions = slots;

            let snapshot = waiting_at_kick_off(&mut game).snapshot();

            let sixth = &snapshot.away_team.players[6].id;
            assert_eq!(snapshot.away_slot_positions[sixth], "CentralMidfielder");
            assert_eq!(snapshot.away_slot_positions.len(), 11);
        }

        /// The home eleven's ids, slot by slot.
        fn home_eleven(session: &LiveMatchSession) -> Vec<String> {
            super::super::starter_ids(session.match_state.team(Side::Home))
        }

        /// `game`'s match waiting at kick-off, after the manager asked for the best eleven.
        fn with_the_best_eleven(game: &mut Game) -> LiveMatchSession {
            let mut session = waiting_at_kick_off(game);
            session
                .field_best_eleven_before_kick_off(&game.players)
                .expect("the eleven can be fielded");
            session
        }

        /// Given a squad with four centre-backs better than both full-backs, and a saved eleven with
        ///       two of its players in each other's slot
        /// When the manager asks for the best eleven before the match
        /// Then the full-backs keep their slots, two of the centre-backs come in, and the side is
        ///      the one a club with no saved eleven kicks off with, slot by slot
        #[test]
        fn the_best_eleven_is_the_one_kick_off_picks_with_each_man_in_his_slot() {
            let mut game = the_users_league_match();
            for index in 0..4 {
                let id = format!("user-stopper{index}");
                game.players
                    .push(rated_player(&id, "user", Position::CenterBack, 70));
            }
            let mut nobody_saved = game.clone();
            nobody_saved.teams[0].starting_xi_ids.clear();
            let kicked_off = home_eleven(&waiting_at_kick_off(&mut nobody_saved));
            game.teams[0].starting_xi_ids.swap(5, 9);

            let eleven = home_eleven(&with_the_best_eleven(&mut game));

            assert_eq!(eleven, kicked_off);
            assert_eq!(eleven[1], "user-xi1", "the left-back");
            assert_eq!(eleven[4], "user-xi4", "the right-back");
            assert!(eleven[2].starts_with("user-stopper"), "{}", eleven[2]);
            assert!(eleven[3].starts_with("user-stopper"), "{}", eleven[3]);
        }

        /// Given a manager who moved a centre midfielder's slot to defensive midfield, with a
        ///       natural of that position on the bench
        /// When he asks for the best eleven before the match
        /// Then the natural plays the moved slot at his full figure, and the man he replaced waits
        ///      on the bench as a midfielder at his best in every line
        #[test]
        fn the_best_eleven_fills_a_moved_slot_as_it_was_moved() {
            let mut game = with_a_moved_midfielder();
            let holder = rated_player("user-holder", "user", Position::DefensiveMidfielder, 65);
            game.players.push(holder);

            let session = with_the_best_eleven(&mut game);

            assert_eq!(home_eleven(&session)[6], "user-holder");
            let positions = session.snapshot().home_slot_positions;
            assert_eq!(positions["user-holder"], "DefensiveMidfielder");
            let familiarity = familiarity(&session);
            assert!((familiarity["user-holder"][MIDFIELD] - 1.0).abs() < 1e-12);
            let benched = session
                .match_state
                .bench(Side::Home)
                .iter()
                .find(|player| player.id == "user-xi6")
                .expect("the centre midfielder left out is on the bench");
            assert_eq!(benched.position, engine::Position::Midfielder);
            assert!((benched.line_familiarity[MIDFIELD] - 1.0).abs() < 1e-12);
        }

        /// Given a match waiting at kick-off, and its left-back hurt since it was set up
        /// When the manager asks for the best eleven
        /// Then the left-back is not in it: only who may play today is picked
        #[test]
        fn the_best_eleven_leaves_out_who_may_not_play_today() {
            let mut game = the_users_league_match();
            let mut session = waiting_at_kick_off(&mut game);
            let left_back = game.players.iter_mut().find(|p| p.id == "user-xi1");
            left_back.expect("the left-back is at the club").injury = Some(Injury {
                name: "knock".to_string(),
                days_remaining: 5,
            });

            session
                .field_best_eleven_before_kick_off(&game.players)
                .expect("the eleven can be fielded");

            let eleven = home_eleven(&session);
            assert_eq!(eleven.len(), 11);
            assert!(!eleven.contains(&"user-xi1".to_string()));
        }

        /// Given a match that has kicked off
        /// When the manager asks for the best eleven
        /// Then it is refused and the same men play on
        #[test]
        fn the_best_eleven_is_refused_once_the_match_has_kicked_off() {
            let mut game = the_users_league_match();
            game.teams[0].starting_xi_ids.swap(5, 9);
            let mut session = waiting_at_kick_off(&mut game);
            session.step().expect("the match kicks off");
            let before = home_eleven(&session);

            let refused = session
                .field_best_eleven_before_kick_off(&game.players)
                .err();

            assert_eq!(
                refused.as_deref(),
                Some("be.error.liveMatch.preMatchSwapTooLate")
            );
            assert_eq!(home_eleven(&session), before);
        }

        /// Given a match waiting at kick-off in a 4-4-2
        /// When the manager changes it to a 3-5-2
        /// Then every starter plays at the figure of the slot he now stands in
        #[test]
        fn a_change_of_shape_before_kick_off_still_moves_every_starters_familiarity() {
            let mut game = the_users_league_match();
            let mut session = waiting_at_kick_off(&mut game);
            let before = familiarity(&session);

            session
                .apply_command(MatchCommand::ChangeFormation {
                    side: Side::Home,
                    formation: "3-5-2".to_string(),
                })
                .expect("the shape is valid");

            assert_ne!(familiarity(&session), before, "somebody changed slot");
            let starters = &session.match_state.team(Side::Home).players;
            for (starter, slot) in starters.iter().zip(formation_slots("3-5-2")) {
                let player = game
                    .players
                    .iter()
                    .find(|player| player.id == starter.id)
                    .expect("the starter is at the club");
                assert_eq!(
                    starter.line_familiarity,
                    line_familiarity(player, Some(&slot)),
                    "{} at {slot:?}",
                    starter.id
                );
            }
        }
    }
}
