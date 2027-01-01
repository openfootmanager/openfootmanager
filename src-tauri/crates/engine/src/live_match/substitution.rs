use crate::event::{EventType, MatchEvent};
use crate::types::{PlayerData, PlayerRole, Position, Side, Zone};

use super::goalkeeper::InGoal;
use super::{LiveMatchState, MatchPhase, SubstitutionRecord};

/// What a substitution leaves its substitute with: the slot he takes (by its index in the eleven),
/// the position he plays there and the role he keeps in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubstituteArrival {
    pub slot_index: usize,
    pub position: Position,
    pub role: PlayerRole,
}

// ---------------------------------------------------------------------------
// Substitution mechanics
// ---------------------------------------------------------------------------

impl LiveMatchState {
    /// Why nothing about the sides may change any more: the match has been decided. A player brought
    /// on now would be credited with an appearance in a match he never played in.
    pub(super) fn refuse_once_over(&self) -> Result<(), String> {
        if self.has_more_to_play() {
            return Ok(());
        }
        Err("be.error.liveMatch.matchOver".into())
    }

    /// Why `side` may not make a substitution now, whoever it is for.
    fn refuse_any_substitution(&self, side: Side) -> Result<(), String> {
        self.refuse_once_over()?;
        let subs_made = match side {
            Side::Home => self.home_subs_made,
            Side::Away => self.away_subs_made,
        };
        if subs_made >= self.max_subs {
            return Err("be.error.liveMatch.maxSubstitutionsReached".into());
        }

        // A shootout is taken by the players on the pitch at the final whistle of extra time,
        // and its kicking order is fixed from them, so nobody comes on or off after it.
        if matches!(
            self.phase,
            MatchPhase::ExtraTimeEnd | MatchPhase::PenaltyShootout
        ) {
            return Err("be.error.liveMatch.noSubstitutionsForShootout".into());
        }
        Ok(())
    }

    /// The players on `side`'s bench who may still come on, in bench order: none once it has used
    /// its substitutions, after extra time, or once the match is over.
    pub(super) fn can_come_on(&self, side: Side) -> Vec<String> {
        if self.refuse_any_substitution(side).is_err() {
            return Vec::new();
        }
        self.bench(side)
            .iter()
            .filter(|player| self.refuse_bringing_on(&player.id).is_ok())
            .map(|player| player.id.clone())
            .collect()
    }

    /// Why `side` may not take `player_off_id` off now, whoever would come on.
    fn refuse_substitution_of(&self, side: Side, player_off_id: &str) -> Result<(), String> {
        self.refuse_any_substitution(side)?;
        if self.was_sent_off(player_off_id) {
            return Err("be.error.liveMatch.cannotSubstituteSentOffPlayer".into());
        }
        Ok(())
    }

    /// Why `player_on_id` may not come on: he was already substituted off.
    fn refuse_bringing_on(&self, player_on_id: &str) -> Result<(), String> {
        let already_subbed_off = self
            .substitutions
            .iter()
            .any(|record| record.player_off_id == player_on_id);
        if already_subbed_off {
            return Err("be.error.liveMatch.playerAlreadySubstitutedOff".into());
        }
        Ok(())
    }

    /// Bring `player_on_id` on for `player_off_id`, and say what that leaves him with.
    pub(super) fn do_substitution(
        &mut self,
        side: Side,
        player_off_id: &str,
        player_on_id: &str,
    ) -> Result<SubstituteArrival, String> {
        self.refuse_substitution_of(side, player_off_id)?;

        let team = self.team_mut(side);
        let off_idx = team
            .players
            .iter()
            .position(|p| p.id == player_off_id)
            .ok_or("be.error.liveMatch.playerNotOnPitch")?;

        self.refuse_bringing_on(player_on_id)?;

        // Asked before either list is disturbed, and before the bench is
        // borrowed to take the incoming player off it.
        let keeper_id = self
            .keeper_on_the_pitch(side)
            .map(|keeper| keeper.id.clone());
        let in_goal = keeper_id.as_deref().map(|id| self.in_goal(id));
        let nobody_in_goal = in_goal.is_none();

        let bench = match side {
            Side::Home => &mut self.home_bench,
            Side::Away => &mut self.away_bench,
        };
        let on_idx = bench
            .iter()
            .position(|p| p.id == player_on_id)
            .ok_or("be.error.liveMatch.playerNotOnBench")?;

        let mut player_on = bench.remove(on_idx);
        let player_off = self.team_mut(side).players.remove(off_idx);

        // The XI is slot-aligned (entry i plays formation slot i), so the sub
        // takes over the vacated slot: same index, and the slot's position —
        // players are simulated where they actually play, not where they'd
        // naturally play. `line_on_arrival` has the exceptions, in goal.
        let (position, role) = self.arrival(
            side,
            (off_idx, player_off_id, player_off.position),
            &player_on,
            in_goal,
        );
        let takes_over_from =
            keeper_id.filter(|keeper| position == Position::Goalkeeper && keeper != player_off_id);
        let his_own = player_on.position;
        match (his_own, position) {
            (Position::Goalkeeper, line) if line != Position::Goalkeeper => {
                self.goalkeepers_in_the_outfield
                    .insert(player_on.id.clone());
            }
            (_, Position::Goalkeeper) if his_own != Position::Goalkeeper => {
                self.rated_as.entry(player_on.id.clone()).or_insert(his_own);
            }
            _ => {}
        }
        player_on.position = position;
        player_on.role = role;

        // Initialize condition for incoming player
        self.player_conditions
            .insert(player_on.id.clone(), player_on.condition as f64);

        self.team_mut(side).players.insert(off_idx, player_on);
        if let Some(stand_in) = takes_over_from {
            self.leave_goal_for(side, &stand_in, off_idx, player_off.position);
        } else if nobody_in_goal && his_own == Position::Goalkeeper {
            self.take_the_empty_goal(side, off_idx, player_off.position);
        }
        self.clear_formation_slots(side);

        // Move subbed-off player to bench (they can't come back, but we keep them)
        match side {
            Side::Home => self.home_bench.push(player_off),
            Side::Away => self.away_bench.push(player_off),
        }

        *match side {
            Side::Home => &mut self.home_subs_made,
            Side::Away => &mut self.away_subs_made,
        } += 1;

        self.record_substitution(side, player_off_id, player_on_id);
        // Asked last: a goalkeeper who takes the goal over has changed places since he came on.
        let slot_index = self
            .team_ref(side)
            .players
            .iter()
            .position(|player| player.id == player_on_id)
            .unwrap_or(off_idx);
        Ok(SubstituteArrival {
            slot_index,
            position,
            role,
        })
    }

    fn record_substitution(&mut self, side: Side, player_off_id: &str, player_on_id: &str) {
        let evt = MatchEvent::new(
            self.current_minute,
            EventType::Substitution,
            side,
            Zone::Midfield,
        )
        .with_player(player_on_id)
        .with_secondary(player_off_id);
        self.unreported_events.push(evt.clone());
        self.events.push(evt);
        self.substitutions.push(SubstitutionRecord {
            minute: self.current_minute,
            side,
            player_off_id: player_off_id.to_string(),
            player_on_id: player_on_id.to_string(),
        });
    }

    /// What each swap of `swaps` (starter off, bench player on) would leave its substitute with,
    /// in the order they would be made: they are made on a copy of the match, so a later swap
    /// meets the state the earlier ones leave. A swap the substitution would refuse gets the key
    /// it refuses with, and so does each after it (the first refusal's), since a plan of changes
    /// stops there.
    pub fn arrivals_in_order(
        &self,
        side: Side,
        swaps: &[(&str, &str)],
    ) -> Vec<Result<SubstituteArrival, String>> {
        let mut trial = self.clone();
        let mut first_refusal: Option<String> = None;
        swaps
            .iter()
            .map(|&(player_off_id, player_on_id)| {
                if let Some(refusal) = &first_refusal {
                    return Err(refusal.clone());
                }
                let arrival = trial.do_substitution(side, player_off_id, player_on_id);
                first_refusal = arrival.as_ref().err().cloned();
                arrival
            })
            .collect()
    }

    /// The position and role a substitute has on taking over the slot of `off`, given by its
    /// index, its player and the position he played: the position `line_on_arrival` gives him, and
    /// his role unless the slot does not admit it. `in_goal` is who keeps goal before the change.
    fn arrival(
        &self,
        side: Side,
        off: (usize, &str, Position),
        player_on: &PlayerData,
        in_goal: Option<InGoal<'_>>,
    ) -> (Position, PlayerRole) {
        let (off_idx, off_id, off_position) = off;
        let position = line_on_arrival((off_id, off_position), player_on.position, in_goal);
        let role = if self.slot_admits_role(side, off_idx, position, player_on.role) {
            player_on.role
        } else {
            PlayerRole::Standard
        };
        (position, role)
    }

    pub(super) fn slot_admits_role(
        &self,
        side: Side,
        index: usize,
        position: Position,
        role: PlayerRole,
    ) -> bool {
        let slots = match side {
            Side::Home => &self.home_slot_roles,
            Side::Away => &self.away_slot_roles,
        };
        let slot_index = if position == Position::Goalkeeper {
            0
        } else {
            index
        };
        slots
            .as_ref()
            .and_then(|roles| roles.get(slot_index))
            .map_or_else(|| role.suits(position), |roles| roles.contains(&role))
    }

    /// Set the admitted roles for each formation slot, supplied by the host's formation rules.
    /// The host must replace these after changing the formation.
    pub fn set_slot_roles(&mut self, side: Side, roles: Vec<Vec<PlayerRole>>) {
        match side {
            Side::Home => self.home_slot_roles = Some(roles),
            Side::Away => self.away_slot_roles = Some(roles),
        }
    }

    /// Restore the bench line of a player who left a pre-match slot.
    pub fn set_bench_position(&mut self, side: Side, player_id: &str, position: Position) {
        let bench = match side {
            Side::Home => &mut self.home_bench,
            Side::Away => &mut self.away_bench,
        };
        if let Some(player) = bench.iter_mut().find(|player| player.id == player_id) {
            player.position = position;
        }
    }

    /// Give `player_id`, in `side`'s eleven or on its bench, `line_familiarity`. For a caller that
    /// knows where a player now plays better than the engine can: the engine knows his line, not
    /// his slot within it (`PlayerData::line_familiarity`). Whether he was found.
    pub fn set_line_familiarity(
        &mut self,
        side: Side,
        player_id: &str,
        line_familiarity: [f64; 4],
    ) -> bool {
        let (team, bench) = match side {
            Side::Home => (&mut self.home, &mut self.home_bench),
            Side::Away => (&mut self.away, &mut self.away_bench),
        };
        match team
            .players
            .iter_mut()
            .chain(bench.iter_mut())
            .find(|player| player.id == player_id)
        {
            Some(player) => {
                player.line_familiarity = line_familiarity;
                true
            }
            None => false,
        }
    }

    /// Give `player_id`, in `side`'s eleven or on its bench, `morale_factor`, kept within the range
    /// the engine allows (`PlayerData::morale_factor`). For a caller that learns a player's mood
    /// mid-match (the half-time talk). Whether he was found: a player of the club who is not in
    /// the match is not.
    pub fn set_morale_factor(&mut self, side: Side, player_id: &str, morale_factor: f64) -> bool {
        let (team, bench) = match side {
            Side::Home => (&mut self.home, &mut self.home_bench),
            Side::Away => (&mut self.away, &mut self.away_bench),
        };
        match team
            .players
            .iter_mut()
            .chain(bench.iter_mut())
            .find(|player| player.id == player_id)
        {
            Some(player) => {
                player.morale_factor = crate::shared::clamp_morale_factor(morale_factor);
                true
            }
            None => false,
        }
    }

    /// Give `player_id`, on `side`'s bench, `role`: the role he plays if he comes on. For a
    /// caller that knows a role the bench copy was built without (a role saved after the match
    /// was built). The caller checks the role at the bench position; substitution checks the
    /// destination slot. Whether he was found on the bench.
    pub fn set_bench_role(&mut self, side: Side, player_id: &str, role: PlayerRole) -> bool {
        let bench = match side {
            Side::Home => &mut self.home_bench,
            Side::Away => &mut self.away_bench,
        };
        match bench.iter_mut().find(|player| player.id == player_id) {
            Some(player) => {
                player.role = role;
                true
            }
            None => false,
        }
    }

    /// Pre-match swap: exchange a starting player with a bench player without
    /// counting as a substitution. Only valid during PreKickOff phase.
    pub(super) fn do_pre_match_swap(
        &mut self,
        side: Side,
        player_off_id: &str,
        player_on_id: &str,
    ) -> Result<(), String> {
        let team = self.team_mut(side);
        let off_idx = team
            .players
            .iter()
            .position(|p| p.id == player_off_id)
            .ok_or("be.error.liveMatch.playerNotInStartingXi")?;

        let bench = match side {
            Side::Home => &mut self.home_bench,
            Side::Away => &mut self.away_bench,
        };
        let on_idx = bench
            .iter()
            .position(|p| p.id == player_on_id)
            .ok_or("be.error.liveMatch.playerNotOnBench")?;

        let mut player_on = bench.remove(on_idx);
        let player_off = self.team_mut(side).players.remove(off_idx);

        // The XI is slot-aligned (entry i plays formation slot i). Removing the
        // outgoing player and pushing the incoming one to the END shifted every
        // later starter into a different slot and dropped the newcomer into the
        // last one — the lineup visibly "reorganized" after a swap. Keep the
        // vacated index and adopt the slot's position instead.
        if player_on.position == Position::Goalkeeper && player_off.position != Position::Goalkeeper
        {
            self.goalkeepers_in_the_outfield
                .insert(player_on.id.clone());
        }
        player_on.position = player_off.position;
        let has_slot_roles = match side {
            Side::Home => self.home_slot_roles.is_some(),
            Side::Away => self.away_slot_roles.is_some(),
        };
        if has_slot_roles
            && !self.slot_admits_role(side, off_idx, player_on.position, player_on.role)
        {
            player_on.role = PlayerRole::Standard;
        }

        // Initialize condition for incoming player
        self.player_conditions
            .insert(player_on.id.clone(), player_on.condition as f64);

        self.team_mut(side).players.insert(off_idx, player_on);
        self.clear_formation_slots(side);

        // Move swapped-out player to bench
        match side {
            Side::Home => self.home_bench.push(player_off),
            Side::Away => self.away_bench.push(player_off),
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Formation mechanics
    // -----------------------------------------------------------------------

    pub(super) fn clear_formation_slots(&mut self, side: Side) {
        match side {
            Side::Home => self.home_formation_slots.clear(),
            Side::Away => self.away_formation_slots.clear(),
        }
    }

    /// Parse a formation string like "4-4-2" into (defenders, midfielders, forwards).
    pub(super) fn parse_formation(formation: &str) -> (usize, usize, usize) {
        let parts: Vec<usize> = formation
            .split('-')
            .filter_map(|s| s.parse().ok())
            .collect();
        match parts.len() {
            3 => (parts[0], parts[1], parts[2]),
            4 => (parts[0], parts[1] + parts[2], parts[3]), // e.g. 4-2-3-1
            _ => (4, 4, 2),                                 // fallback
        }
    }

    /// Apply a formation change with as few players moving as possible.
    ///
    /// A player stays in his line while the new shape has room for him. A line with too many
    /// passes its best-suited player one line toward the line that is short, so a back five takes
    /// its extra defender from midfield, never from the strikers, and a change to the same shape
    /// moves nobody. The eleven is then regrouped back to front, so player i keeps playing slot i
    /// of the new formation, which is how the pitch is drawn.
    pub(super) fn apply_formation(&mut self, side: Side, formation: &str) {
        let (num_def, num_mid, num_fwd) = Self::parse_formation(formation);
        let on_the_pitch: Vec<bool> = self
            .team_ref(side)
            .players
            .iter()
            .map(|player| self.is_on_the_pitch(side, &player.id))
            .collect();
        let team = self.team_ref(side);
        let old_formation = team.formation.clone();
        let changing_shape = old_formation != formation;
        let slots: Vec<_> = team
            .players
            .iter()
            .zip(&on_the_pitch)
            .map(|(player, &playing)| (player.id.clone(), player.position, playing))
            .collect();
        let history = match side {
            Side::Home => &mut self.home_formation_slots,
            Side::Away => &mut self.away_formation_slots,
        };
        history.insert(old_formation, slots.clone());
        let previous = history
            .get(formation)
            .filter(|previous| {
                changing_shape
                    && previous.len() == slots.len()
                    && previous.iter().all(|(id, _, playing)| {
                        slots
                            .iter()
                            .any(|(current, _, active)| current == id && active == playing)
                    })
            })
            .cloned();
        let team = self.team_mut(side);
        team.formation = formation.to_string();
        if let Some(previous) = previous {
            team.players
                .sort_by_key(|player| previous.iter().position(|(id, _, _)| id == &player.id));
            for (player, (_, position, _)) in team.players.iter_mut().zip(previous) {
                player.position = position;
            }
            return;
        }
        rebalance_lines(
            &mut team.players,
            &on_the_pitch,
            [num_def, num_mid, num_fwd],
        );
        self.list_the_missing_where_they_are_missed(side, [num_def, num_mid, num_fwd]);
        self.team_mut(side)
            .players
            .sort_by_key(|player| line_rank(player.position));
    }

    /// Whoever comes on for a player off injured plays in the line he is listed in, and so does an
    /// outfielder in goal who goes back to the place a departed keeper is listed in. After a change
    /// of shape that is a line with a place free: his own while it has one, otherwise the nearest.
    /// Anybody else sent off stays in his, as nobody takes his place.
    fn list_the_missing_where_they_are_missed(&mut self, side: Side, wanted: [usize; 3]) {
        let players = &self.team_ref(side).players;
        let mut free: [usize; 3] = std::array::from_fn(|line| {
            let playing = players.iter().filter(|player| {
                player.position == OUTFIELD_LINES[line] && self.is_on_the_pitch(side, &player.id)
            });
            wanted[line].saturating_sub(playing.count())
        });
        let place_will_be_taken = |player: &PlayerData| {
            self.injured_off.contains_key(&player.id)
                || self.place_of_the_stand_in.get(&side) == Some(&player.id)
        };
        let mut without_a_place = Vec::new();
        for (index, player) in players.iter().enumerate() {
            let line = OUTFIELD_LINES
                .iter()
                .position(|line| *line == player.position);
            if let Some(line) = line.filter(|_| place_will_be_taken(player)) {
                if free[line] > 0 {
                    free[line] -= 1;
                } else {
                    without_a_place.push((index, line));
                }
            }
        }
        for (index, line) in without_a_place {
            let nearest = (0..3)
                .filter(|&other| free[other] > 0)
                .min_by_key(|&other| other.abs_diff(line));
            if let Some(nearest) = nearest {
                free[nearest] -= 1;
                let player = &mut self.team_mut(side).players[index];
                player.position = OUTFIELD_LINES[nearest];
                let id = player.id.clone();
                self.rated_as.entry(id).or_insert(OUTFIELD_LINES[line]);
            }
        }
    }
}

/// The line a substitute plays in: the line of the player he replaces, except that
/// - a goalkeeper who comes on while nobody, or only an outfielder, is in goal goes in goal,
///   whoever made way for him;
/// - whoever replaces a keeper who has left the pitch plays in the outfield once somebody else is
///   in goal, or the side would have two keepers.
fn line_on_arrival(
    off: (&str, Position),
    his_own: Position,
    in_goal: Option<InGoal<'_>>,
) -> Position {
    let (off_id, off_position) = off;
    let goal_is_his = in_goal.is_none_or(|keeper| keeper.is_a_stand_in);
    match in_goal {
        _ if his_own == Position::Goalkeeper && goal_is_his => Position::Goalkeeper,
        Some(keeper) if off_position == Position::Goalkeeper && keeper.id != off_id => {
            match his_own {
                Position::Goalkeeper => Position::Defender,
                outfield => outfield,
            }
        }
        _ => off_position,
    }
}

const OUTFIELD_LINES: [Position; 3] = [Position::Defender, Position::Midfielder, Position::Forward];

fn line_rank(position: Position) -> usize {
    match position {
        Position::Goalkeeper => 0,
        Position::Defender => 1,
        Position::Midfielder => 2,
        Position::Forward => 3,
    }
}

/// How well a player would fill a line, from the attributes that line asks most of.
fn suitability(player: &PlayerData, line: Position) -> u16 {
    let sum = |values: [u8; 3]| values.iter().map(|&value| u16::from(value)).sum();
    match line {
        Position::Defender => sum([player.defending, player.tackling, player.strength]),
        Position::Midfielder => sum([player.passing, player.vision, player.decisions]),
        Position::Forward => sum([player.shooting, player.dribbling, player.pace]),
        Position::Goalkeeper => 0,
    }
}

/// Move outfielders between lines until each holds `wanted` players or no line has one to
/// spare. Every move is one line, toward the nearest line that is short; a gap two lines away
/// is filled through the middle, and a player who has already moved once is the last choice to
/// move again, so the defender who steps into midfield is not then pushed up front.
///
/// Only players `on_the_pitch` (indexed as `players`) count or move: a player sent off leaves
/// his line one short, and stays where he was.
fn rebalance_lines(players: &mut [PlayerData], on_the_pitch: &[bool], wanted: [usize; 3]) {
    let mut moved: Vec<usize> = Vec::new();
    // Each move closes one place of the gap between two lines, so ten outfielders need at most
    // twenty; the bound only guards against a shape this loop cannot reach.
    for _ in 0..20 {
        let counts = OUTFIELD_LINES.map(|line| {
            players
                .iter()
                .zip(on_the_pitch)
                .filter(|&(player, &playing)| playing && player.position == line)
                .count()
        });
        let Some(short) = (0..3).find(|&line| counts[line] < wanted[line]) else {
            return;
        };
        let Some(spare) = (0..3)
            .filter(|&line| counts[line] > wanted[line])
            .min_by_key(|&line| line.abs_diff(short))
        else {
            return;
        };
        let destination = if spare < short { spare + 1 } else { spare - 1 };
        let from = OUTFIELD_LINES[spare];
        let to = OUTFIELD_LINES[destination];
        let Some(mover) = players
            .iter()
            .enumerate()
            .filter(|&(index, player)| {
                on_the_pitch.get(index) == Some(&true) && player.position == from
            })
            .rev()
            .max_by_key(|(index, player)| (!moved.contains(index), suitability(player, to)))
            .map(|(index, _)| index)
        else {
            return;
        };
        players[mover].position = to;
        moved.push(mover);
    }
}

#[cfg(test)]
mod line_familiarity_tests {
    use crate::live_match::LiveMatchState;
    use crate::types::{
        MatchConfig, PlayStyle, PlayerData, PlayerRole, Position, Side, TacticsConfig, TeamData,
    };

    pub(super) fn player(id: &str, position: Position) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position,
            ovr: 70,
            condition: 100,
            fitness: 100,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 70,
            reflexes: 70,
            aerial: 70,
            traits: vec![],
            role: PlayerRole::Standard,
        }
    }

    pub(super) fn side(prefix: &str) -> TeamData {
        TeamData {
            id: prefix.to_string(),
            name: prefix.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: TacticsConfig::default(),
            players: vec![
                player(&format!("{prefix}_gk"), Position::Goalkeeper),
                player(&format!("{prefix}_d"), Position::Defender),
            ],
        }
    }

    fn state() -> LiveMatchState {
        LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![player("h_sub", Position::Defender)],
            vec![player("a_sub", Position::Defender)],
            false,
        )
    }

    /// Given a bench Poacher and a centre-back slot with explicit admitted roles, when an
    /// engine host swaps him in, then his incompatible role becomes Standard.
    #[test]
    fn a_pre_match_swap_checks_the_destination_slot_role() {
        let mut newcomer = player("poacher", Position::Forward);
        newcomer.role = PlayerRole::Poacher;
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![newcomer],
            vec![],
            false,
        );
        state.set_slot_roles(
            Side::Home,
            vec![
                vec![PlayerRole::Standard],
                vec![PlayerRole::Standard, PlayerRole::Stopper],
            ],
        );
        state
            .apply_command(crate::live_match::MatchCommand::PreMatchSwap {
                side: Side::Home,
                player_off_id: "h_d".into(),
                player_on_id: "poacher".into(),
            })
            .unwrap();
        assert_eq!(state.team(Side::Home).players[1].role, PlayerRole::Standard);
    }

    /// Given a bench Stopper and a centre-back slot that admits him, when an engine host swaps
    /// him in, then his role is retained.
    #[test]
    fn a_pre_match_swap_keeps_a_role_admitted_by_the_destination() {
        let mut newcomer = player("stopper", Position::Defender);
        newcomer.role = PlayerRole::Stopper;
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![newcomer],
            vec![],
            false,
        );
        state.set_slot_roles(
            Side::Home,
            vec![
                vec![PlayerRole::Standard],
                vec![PlayerRole::Standard, PlayerRole::Stopper],
            ],
        );
        state
            .apply_command(crate::live_match::MatchCommand::PreMatchSwap {
                side: Side::Home,
                player_off_id: "h_d".into(),
                player_on_id: "stopper".into(),
            })
            .unwrap();
        assert_eq!(state.team(Side::Home).players[1].role, PlayerRole::Stopper);
    }

    const REFIT: [f64; 4] = [0.9, 0.95, 1.0, 0.9];

    fn lineup(mixed: bool) -> (TeamData, [&'static str; 11]) {
        let mut home = side("h");
        let names = if mixed {
            [
                "gk", "st", "cb1", "cb2", "rb", "lm", "cm1", "cm2", "rm", "lb", "st2",
            ]
        } else {
            [
                "gk", "lb", "cb1", "cb2", "rb", "lm", "cm1", "cm2", "rm", "st1", "st2",
            ]
        };
        home.players = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let position = match i {
                    0 => Position::Goalkeeper,
                    1..=4 => Position::Defender,
                    5..=8 => Position::Midfielder,
                    _ => Position::Forward,
                };
                let mut p = player(name, position);
                if i == 1 {
                    p.passing = 99;
                    p.vision = 99;
                    p.decisions = 99;
                }
                p
            })
            .collect();
        (home, names)
    }

    fn round_trip(mixed: bool) {
        let (home, names) = lineup(mixed);
        let original: Vec<_> = home
            .players
            .iter()
            .map(|p| (p.id.clone(), p.position))
            .collect();
        let mut state = LiveMatchState::new(
            home,
            side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        );
        state.apply_formation(Side::Home, "3-5-2");
        let intermediate: Vec<_> = state
            .team(Side::Home)
            .players
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(
            intermediate,
            [
                names[0], names[2], names[3], names[4], names[1], names[5], names[6], names[7],
                names[8], names[9], names[10]
            ]
        );
        state.apply_formation(Side::Home, "4-4-2");
        let restored: Vec<_> = state
            .team(Side::Home)
            .players
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(restored, names);
        let restored_lines: Vec<_> = state
            .team(Side::Home)
            .players
            .iter()
            .map(|p| (p.id.clone(), p.position))
            .collect();
        assert_eq!(restored_lines, original);
    }

    /// Given a natural 4-4-2, when it changes to 3-5-2 and back, then every slot is restored.
    #[test]
    fn natural_lineup_returns_to_its_slots_after_formation_round_trip() {
        round_trip(false);
    }

    /// Given a mixed 4-4-2, when it changes to 3-5-2 and back, then every slot is restored.
    #[test]
    fn mixed_lineup_returns_to_its_slots_after_formation_round_trip() {
        round_trip(true);
    }

    /// Given a formation change, when two starters exchange slots via the bench,
    /// then returning to the original formation keeps the swap instead of restoring stale slots.
    #[test]
    fn formation_history_does_not_undo_a_bench_swap_between_starters() {
        let (home, _) = lineup(false);
        let mut state = LiveMatchState::new(
            home,
            side("a"),
            MatchConfig::default(),
            vec![player("sub", Position::Defender)],
            vec![],
            false,
        );
        state.apply_formation(Side::Home, "3-5-2");
        state.do_pre_match_swap(Side::Home, "cb1", "sub").unwrap();
        state.do_pre_match_swap(Side::Home, "cb2", "cb1").unwrap();
        state.do_pre_match_swap(Side::Home, "sub", "cb2").unwrap();
        state.apply_formation(Side::Home, "4-4-2");
        let players: Vec<_> = state
            .team(Side::Home)
            .players
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(
            players,
            [
                "gk", "cb2", "cb1", "rb", "lb", "lm", "cm1", "cm2", "rm", "st1", "st2"
            ]
        );
    }

    /// Given a home defender in the eleven,
    /// When his familiarity is set,
    /// Then he carries it, and the away side's players do not.
    #[test]
    fn a_player_in_the_eleven_takes_the_familiarity_he_is_given() {
        let mut state = state();

        assert!(state.set_line_familiarity(Side::Home, "h_d", REFIT));

        assert_eq!(state.team(Side::Home).players[1].line_familiarity, REFIT);
        assert_eq!(state.team(Side::Away).players[1].line_familiarity, [1.0; 4]);
    }

    /// Given a home substitute on the bench,
    /// When his familiarity is set,
    /// Then he carries it.
    #[test]
    fn a_player_on_the_bench_takes_the_familiarity_he_is_given() {
        let mut state = state();

        assert!(state.set_line_familiarity(Side::Home, "h_sub", REFIT));

        assert_eq!(state.bench(Side::Home)[0].line_familiarity, REFIT);
    }

    /// Given a home substitute on the bench,
    /// When he is given a role,
    /// Then he carries it, and nobody in the eleven or on the other bench does.
    #[test]
    fn a_player_on_the_bench_takes_the_role_he_is_given() {
        let mut state = state();

        assert!(state.set_bench_role(Side::Home, "h_sub", PlayerRole::Stopper));

        assert_eq!(state.bench(Side::Home)[0].role, PlayerRole::Stopper);
        assert_eq!(state.bench(Side::Away)[0].role, PlayerRole::Standard);
        assert_eq!(state.team(Side::Home).players[1].role, PlayerRole::Standard);
    }

    /// Given a home player in the eleven,
    /// When a bench role is asked for him,
    /// Then he is not found there and keeps his role.
    #[test]
    fn a_player_in_the_eleven_is_not_on_the_bench() {
        let mut state = state();

        assert!(!state.set_bench_role(Side::Home, "h_d", PlayerRole::Stopper));

        assert_eq!(state.team(Side::Home).players[1].role, PlayerRole::Standard);
    }

    /// Given the away side's substitute,
    /// When the home side's familiarity is set for him,
    /// Then nobody is found and nothing changes.
    #[test]
    fn a_player_not_on_that_side_is_not_found() {
        let mut state = state();

        assert!(!state.set_line_familiarity(Side::Home, "a_sub", REFIT));

        assert_eq!(state.bench(Side::Away)[0].line_familiarity, [1.0; 4]);
    }
}

#[cfg(test)]
mod substituted_role_tests {
    use super::line_familiarity_tests::{player, side};
    use crate::live_match::{LiveMatchState, MatchCommand};
    use crate::types::{MatchConfig, PlayerRole, Position, Side};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// The role of the player who comes on for the home defender, `bench` waiting on the home
    /// bench with `role`.
    fn role_after_coming_on(bench: Position, role: PlayerRole) -> PlayerRole {
        let mut substitute = player("h_sub", bench);
        substitute.role = role;
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![substitute],
            vec![player("a_sub", Position::Defender)],
            false,
        );
        state.step_minute(&mut StdRng::seed_from_u64(1)).unwrap();
        state
            .apply_command(MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_d".to_string(),
                player_on_id: "h_sub".to_string(),
            })
            .expect("the substitution is legal");
        state
            .team(Side::Home)
            .players
            .iter()
            .find(|player| player.id == "h_sub")
            .map(|player| player.role)
            .expect("he is on the pitch")
    }

    /// Given a Poacher on the bench,
    /// When he comes on for a defender and takes his slot in the back line,
    /// Then he plays the slot on Standard: a Poacher is not a defender's role, and carrying it
    /// there would put the Poacher's defensive penalty on a defence.
    #[test]
    fn a_role_the_slot_does_not_admit_is_dropped_by_a_substitution() {
        assert_eq!(
            role_after_coming_on(Position::Forward, PlayerRole::Poacher),
            PlayerRole::Standard
        );
    }

    /// Given an Attacking Full-Back on the bench,
    /// When he comes on for a defender,
    /// Then he keeps the role: the slot he takes admits it.
    #[test]
    fn a_role_the_slot_admits_is_kept_by_a_substitution() {
        assert_eq!(
            role_after_coming_on(Position::Defender, PlayerRole::AttackingFB),
            PlayerRole::AttackingFB
        );
    }
}

#[cfg(test)]
mod morale_factor_tests {
    use super::line_familiarity_tests::{player, side};
    use crate::live_match::LiveMatchState;
    use crate::types::{MatchConfig, Position, Side};

    fn state() -> LiveMatchState {
        LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![player("h_sub", Position::Defender)],
            vec![player("a_sub", Position::Defender)],
            false,
        )
    }

    /// Given a player in the eleven
    /// When his morale factor is set
    /// Then he takes it, and the other side's players are untouched
    #[test]
    fn a_player_in_the_eleven_takes_the_morale_factor_he_is_given() {
        let mut state = state();

        assert!(state.set_morale_factor(Side::Home, "h_d", 1.02));

        assert_eq!(state.team(Side::Home).players[1].morale_factor, 1.02);
        assert_eq!(state.team(Side::Home).players[0].morale_factor, 1.0);
        assert_eq!(state.team(Side::Away).players[1].morale_factor, 1.0);
    }

    /// Given a player on the bench
    /// When his morale factor is set
    /// Then he takes it, so a substitute comes on in the mood the talk left him in
    #[test]
    fn a_player_on_the_bench_takes_the_morale_factor_he_is_given() {
        let mut state = state();

        assert!(state.set_morale_factor(Side::Home, "h_sub", 0.98));

        assert_eq!(state.bench(Side::Home)[0].morale_factor, 0.98);
    }

    /// Given a player of the other side
    /// When he is named for this side
    /// Then he is not found and nothing changes
    #[test]
    fn a_player_of_the_other_side_is_not_found() {
        let mut state = state();

        assert!(!state.set_morale_factor(Side::Home, "a_sub", 1.02));

        assert_eq!(state.bench(Side::Away)[0].morale_factor, 1.0);
    }

    /// Given a factor outside what the engine allows, or one that is not a number
    /// When it is set
    /// Then it is held within the range, and a non-number is neutral
    #[test]
    fn a_factor_outside_the_range_is_held_within_it() {
        let mut state = state();

        state.set_morale_factor(Side::Home, "h_d", 5.0);
        assert_eq!(state.team(Side::Home).players[1].morale_factor, 1.1);
        state.set_morale_factor(Side::Home, "h_d", -2.0);
        assert_eq!(state.team(Side::Home).players[1].morale_factor, 0.9);
        state.set_morale_factor(Side::Home, "h_d", f64::NAN);
        assert_eq!(state.team(Side::Home).players[1].morale_factor, 1.0);
    }
}

#[cfg(test)]
mod booked_player_tests {
    use super::line_familiarity_tests::{player, side};
    use crate::live_match::{LiveMatchState, MatchCommand};
    use crate::types::{MatchConfig, Position, Side};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Two sides of two on the pitch (`h_gk`, `h_d`, `a_gk`, `a_d`) and one substitute each.
    fn state() -> LiveMatchState {
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![player("h_sub", Position::Defender)],
            vec![player("a_sub", Position::Defender)],
            false,
        );
        state.step_minute(&mut StdRng::seed_from_u64(1)).unwrap();
        state
    }

    fn substitute(state: &mut LiveMatchState, side: Side, off: &str, on: &str) {
        state
            .apply_command(MatchCommand::Substitute {
                side,
                player_off_id: off.to_string(),
                player_on_id: on.to_string(),
            })
            .expect("the substitution is legal");
    }

    /// Given a home defender who has a yellow card,
    /// When he is substituted off and a snapshot is taken,
    /// Then his card is still the home side's, and the away side has none.
    #[test]
    fn a_booked_home_player_substituted_off_keeps_his_card_on_his_side() {
        let mut state = state();
        state.yellows.insert("h_d".to_string(), 1);

        substitute(&mut state, Side::Home, "h_d", "h_sub");
        let snapshot = state.snapshot();

        assert_eq!(snapshot.home_yellows.get("h_d"), Some(&1));
        assert!(snapshot.away_yellows.is_empty());
    }

    /// Given an away defender who has a yellow card,
    /// When he is substituted off and a snapshot is taken,
    /// Then his card is still the away side's, and the home side has none.
    /// (Characterisation: the away side only kept it because the fallback branch was "away".)
    #[test]
    fn a_booked_away_player_substituted_off_keeps_his_card_on_his_side() {
        let mut state = state();
        state.yellows.insert("a_d".to_string(), 1);

        substitute(&mut state, Side::Away, "a_d", "a_sub");
        let snapshot = state.snapshot();

        assert_eq!(snapshot.away_yellows.get("a_d"), Some(&1));
        assert!(snapshot.home_yellows.is_empty());
    }

    /// Given a booked player on each side, the home one substituted off,
    /// When a snapshot is taken,
    /// Then each card is on its own side's map.
    #[test]
    fn each_side_keeps_its_own_cards_when_only_one_player_has_gone_to_the_bench() {
        let mut state = state();
        state.yellows.insert("h_d".to_string(), 1);
        state.yellows.insert("a_gk".to_string(), 1);

        substitute(&mut state, Side::Home, "h_d", "h_sub");
        let snapshot = state.snapshot();

        assert_eq!(snapshot.home_yellows.len(), 1);
        assert_eq!(snapshot.home_yellows.get("h_d"), Some(&1));
        assert_eq!(snapshot.away_yellows.len(), 1);
        assert_eq!(snapshot.away_yellows.get("a_gk"), Some(&1));
    }

    /// Given a home defender who tired to 33 on the pitch (his live condition, kept by the match
    ///       apart from the number he started with) and is then substituted off,
    /// When a snapshot is taken,
    /// Then his bench entry carries the 33 he left the pitch with, not the 100 he started with.
    #[test]
    fn a_player_substituted_off_keeps_the_condition_he_left_the_pitch_with() {
        let mut state = state();
        state.player_conditions.insert("h_d".to_string(), 33.4);

        substitute(&mut state, Side::Home, "h_d", "h_sub");
        let snapshot = state.snapshot();

        let on_the_bench = snapshot
            .home_bench
            .iter()
            .find(|player| player.id == "h_d")
            .expect("the player taken off is on the bench");
        assert_eq!(on_the_bench.condition, 33);
    }

    /// Given a substitute who never played, on each side's bench,
    /// When a snapshot is taken,
    /// Then he reads the condition he came to the match with: nothing has tired him.
    #[test]
    fn a_substitute_who_has_not_played_keeps_his_starting_condition() {
        let state = state();

        let snapshot = state.snapshot();

        assert_eq!(snapshot.home_bench[0].condition, 100);
        assert_eq!(snapshot.away_bench[0].condition, 100);
    }
}

#[cfg(test)]
mod arrivals_in_order_tests {
    use super::SubstituteArrival;
    use super::line_familiarity_tests::{player, side};
    use crate::live_match::LiveMatchState;
    use crate::types::{MatchConfig, PlayerRole, Position, Side};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Two sides of two on the pitch (`h_gk`, `h_d`, `a_gk`, `a_d`) and one defender substitute
    /// each, the home substitute on the role `Stopper`.
    fn state() -> LiveMatchState {
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![player("h_sub", Position::Defender)],
            vec![player("a_sub", Position::Defender)],
            false,
        );
        state.step_minute(&mut StdRng::seed_from_u64(1)).unwrap();
        state.home_bench[0].role = PlayerRole::Stopper;
        state
    }

    /// The role one swap would leave its substitute with, asked on its own.
    fn role_after(state: &LiveMatchState, off: &str, on: &str) -> Result<PlayerRole, String> {
        state
            .arrivals_in_order(Side::Home, &[(off, on)])
            .remove(0)
            .map(|arrival| arrival.role)
    }

    /// Given a substitute on the role Stopper and a vacated defender's slot that admits it,
    /// When the role after he comes on is asked,
    /// Then he keeps Stopper.
    #[test]
    fn a_substitute_keeps_a_role_the_vacated_slot_admits() {
        let state = state();

        let role = role_after(&state, "h_d", "h_sub");

        assert_eq!(role, Ok(PlayerRole::Stopper));
    }

    /// Given the same substitute and a vacated slot whose admitted roles are Standard only (the
    /// same line, but the slot is not a stopper's),
    /// When the role after he comes on is asked,
    /// Then it is Standard: the slot decides, not the line.
    #[test]
    fn a_substitute_loses_a_role_the_vacated_slot_does_not_admit() {
        let mut state = state();
        state.set_slot_roles(
            Side::Home,
            vec![vec![PlayerRole::Standard], vec![PlayerRole::Standard]],
        );

        let role = role_after(&state, "h_d", "h_sub");

        assert_eq!(role, Ok(PlayerRole::Standard));
    }

    /// Given the same slots,
    /// When the substitution is then really made,
    /// Then the role the question gave is the one the substitute has on the pitch.
    #[test]
    fn the_role_asked_for_is_the_role_the_substitution_gives() {
        let mut state = state();
        state.set_slot_roles(
            Side::Home,
            vec![vec![PlayerRole::Standard], vec![PlayerRole::Standard]],
        );
        let asked = role_after(&state, "h_d", "h_sub").unwrap();

        state
            .apply_command(crate::live_match::MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_d".to_string(),
                player_on_id: "h_sub".to_string(),
            })
            .expect("the substitution is legal");

        let on_the_pitch = state
            .team(Side::Home)
            .players
            .iter()
            .find(|p| p.id == "h_sub");
        assert_eq!(on_the_pitch.map(|p| p.role), Some(asked));
    }

    /// Given a question about a swap,
    /// When it is asked,
    /// Then nothing is made: the substitute is still on the bench and no substitution is counted.
    #[test]
    fn asking_makes_no_substitution() {
        let state = state();

        role_after(&state, "h_d", "h_sub").expect("the swap is legal, so the question is answered");

        assert_eq!(state.bench(Side::Home).len(), 1);
        assert_eq!(state.home_subs_made, 0);
    }

    /// Given a starter who is not on the pitch, or a substitute who is not on the bench,
    /// When the role is asked,
    /// Then the answer is the translation key the substitution itself refuses with.
    #[test]
    fn a_swap_that_could_not_be_made_has_no_role() {
        let state = state();

        assert_eq!(
            role_after(&state, "nobody", "h_sub"),
            Err("be.error.liveMatch.playerNotOnPitch".to_string())
        );
        assert_eq!(
            role_after(&state, "h_d", "nobody"),
            Err("be.error.liveMatch.playerNotOnBench".to_string())
        );
    }

    /// The roles of a plan's answers, for comparing.
    fn roles(answers: &[Result<SubstituteArrival, String>]) -> Vec<Result<PlayerRole, String>> {
        answers
            .iter()
            .cloned()
            .map(|answer| answer.map(|arrival| arrival.role))
            .collect()
    }

    /// Two defenders and the keeper on the pitch, the keeper sent off, and two reserve keepers
    /// on the role `SweeperKeeper`.
    fn keeper_sent_off_with_two_reserve_keepers() -> LiveMatchState {
        let mut home = side("h");
        home.players.push(player("h_d2", Position::Defender));
        let mut reserve_one = player("k1", Position::Goalkeeper);
        let mut reserve_two = player("k2", Position::Goalkeeper);
        reserve_one.role = PlayerRole::SweeperKeeper;
        reserve_two.role = PlayerRole::SweeperKeeper;
        let mut state = LiveMatchState::new(
            home,
            side("a"),
            MatchConfig::default(),
            vec![reserve_one, reserve_two],
            vec![player("a_sub", Position::Defender)],
            false,
        );
        state.step_minute(&mut StdRng::seed_from_u64(1)).unwrap();
        state.off_the_pitch.insert("h_gk".to_string());
        state
    }

    /// Given the keeper sent off, two defenders on the pitch and two reserve keepers on
    /// SweeperKeeper, and a plan that sends a keeper on for each defender,
    /// When the plan's roles are asked in order,
    /// Then the first keeper goes in goal as SweeperKeeper, and the second replaces a defender
    ///      with a keeper already in goal, so he is Standard; asked on its own the second would
    ///      have said SweeperKeeper.
    #[test]
    fn a_later_swap_meets_the_state_the_earlier_ones_leave() {
        let state = keeper_sent_off_with_two_reserve_keepers();

        let in_order = state.arrivals_in_order(Side::Home, &[("h_d", "k1"), ("h_d2", "k2")]);
        let alone = state.arrivals_in_order(Side::Home, &[("h_d2", "k2")]);

        assert_eq!(
            roles(&in_order),
            vec![Ok(PlayerRole::SweeperKeeper), Ok(PlayerRole::Standard)]
        );
        assert_eq!(roles(&alone), vec![Ok(PlayerRole::SweeperKeeper)]);
    }

    /// Given a plan whose second swap names a starter the first already replaced,
    /// When the plan's roles are asked,
    /// Then the second is refused as a starter not on the pitch, as the real second substitution
    ///      would be.
    #[test]
    fn a_starter_already_replaced_is_not_on_the_pitch_for_a_later_swap() {
        let state = keeper_sent_off_with_two_reserve_keepers();

        let answers = state.arrivals_in_order(Side::Home, &[("h_d", "k1"), ("h_d", "k2")]);

        assert_eq!(
            roles(&answers)[1],
            Err("be.error.liveMatch.playerNotOnPitch".to_string())
        );
    }

    /// Given a plan whose first swap would be refused and whose second would be fine,
    /// When the plan's roles are asked,
    /// Then the second is not predicted either, and carries the first's refusal: a plan of changes
    ///      stops at its first refusal.
    #[test]
    fn a_plan_stops_at_its_first_refusal() {
        let state = keeper_sent_off_with_two_reserve_keepers();

        let answers = state.arrivals_in_order(Side::Home, &[("nobody", "k1"), ("h_d", "k2")]);

        assert_eq!(
            roles(&answers),
            vec![
                Err("be.error.liveMatch.playerNotOnPitch".to_string()),
                Err("be.error.liveMatch.playerNotOnPitch".to_string())
            ]
        );
    }

    /// What really happens when the swaps are made one after another, as the substitution's own
    /// outcome, to set beside the prediction.
    fn made_in_order(
        state: &mut LiveMatchState,
        swaps: &[(&str, &str)],
    ) -> Vec<Result<(), String>> {
        swaps
            .iter()
            .map(|&(off, on)| {
                state.apply_command(crate::live_match::MatchCommand::Substitute {
                    side: Side::Home,
                    player_off_id: off.to_string(),
                    player_on_id: on.to_string(),
                })
            })
            .collect()
    }

    /// The prediction's outcomes, to set beside what was made.
    fn predicted_outcomes(
        answers: &[Result<SubstituteArrival, String>],
    ) -> Vec<Result<(), String>> {
        answers
            .iter()
            .cloned()
            .map(|answer| answer.map(|_| ()))
            .collect()
    }

    /// Given one substitution left and two swaps that are each legal on their own,
    /// When the plan is asked about and then made one swap after another,
    /// Then the prediction and the sequence agree: the first is made, and the second is refused
    ///      with `maxSubstitutionsReached` in both.
    #[test]
    fn a_plan_counts_against_the_substitutions_left() {
        let mut state = keeper_sent_off_with_two_reserve_keepers();
        state.home_subs_made = state.max_subs - 1;
        let swaps = [("h_d", "k1"), ("h_d2", "k2")];

        let predicted = predicted_outcomes(&state.arrivals_in_order(Side::Home, &swaps));
        let made = made_in_order(&mut state, &swaps);

        assert_eq!(predicted, made);
        assert_eq!(
            made[1],
            Err("be.error.liveMatch.maxSubstitutionsReached".to_string())
        );
    }

    /// Given a plan that brings on the player an earlier change of the plan took off,
    /// When the plan is asked about and then made one swap after another,
    /// Then both say the second is refused as a player already substituted off.
    #[test]
    fn a_player_the_plan_took_off_cannot_come_back_on() {
        let mut state = keeper_sent_off_with_two_reserve_keepers();
        let swaps = [("h_d", "k1"), ("h_d2", "h_d")];

        let predicted = predicted_outcomes(&state.arrivals_in_order(Side::Home, &swaps));
        let made = made_in_order(&mut state, &swaps);

        assert_eq!(predicted, made);
        assert_eq!(
            made[1],
            Err("be.error.liveMatch.playerAlreadySubstitutedOff".to_string())
        );
    }
}

#[cfg(test)]
mod change_of_shape_tests {
    use crate::live_match::{LiveMatchState, MatchCommand};
    use crate::test_support::{full_side, keeper_match_config, player};
    use crate::types::{Position, Side};

    fn kick_off() -> LiveMatchState {
        LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![player("h_sub_fwd", Position::Forward)],
            vec![],
            false,
        )
    }

    fn change_to(state: &mut LiveMatchState, formation: &str) {
        state
            .apply_command(MatchCommand::ChangeFormation {
                side: Side::Home,
                formation: formation.into(),
            })
            .unwrap();
    }

    fn line_of(state: &LiveMatchState, player_id: &str) -> Option<Position> {
        let players = &state.team(Side::Home).players;
        players
            .iter()
            .find(|player| player.id == player_id)
            .map(|player| player.position)
    }

    /// The defenders, midfielders and forwards on the pitch.
    fn lines(state: &LiveMatchState) -> [usize; 3] {
        super::OUTFIELD_LINES.map(|line| {
            let players = state.team(Side::Home).players.iter();
            players
                .filter(|player| {
                    player.position == line && state.is_on_the_pitch(Side::Home, &player.id)
                })
                .count()
        })
    }

    /// Given a 4-4-2 with a midfielder off injured,
    /// When the manager changes to 4-3-3 and then brings a forward on for him,
    /// Then the forward plays up front, and the side is the 4-3-3 he asked for.
    #[test]
    fn a_substitute_for_an_injured_player_completes_the_new_shape() {
        let mut state = kick_off();
        state.take_off_injured(Side::Home, "h_mid1");

        change_to(&mut state, "4-3-3");
        state
            .apply_command(MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_mid1".into(),
                player_on_id: "h_sub_fwd".into(),
            })
            .unwrap();

        assert_eq!(line_of(&state, "h_sub_fwd"), Some(Position::Forward));
        assert_eq!(lines(&state), [4, 3, 3]);
    }

    /// Given a 4-4-2 with a midfielder off injured,
    /// When the manager changes to 4-3-3,
    /// Then the injured man is still rated as the midfielder he played as.
    #[test]
    fn a_change_of_shape_does_not_change_what_an_injured_player_is_rated_as() {
        let mut state = kick_off();
        state.take_off_injured(Side::Home, "h_mid1");

        change_to(&mut state, "4-3-3");

        let rated: Vec<(String, Position)> = state
            .players_rated_in_another_line()
            .into_iter()
            .map(|player| (player.id, player.position))
            .collect();
        assert_eq!(rated, [("h_mid1".to_string(), Position::Midfielder)]);
    }

    /// Given a 4-4-2 with a midfielder off injured and another sent off,
    /// When the manager changes to 4-3-3,
    /// Then the injured one keeps the place midfield still has, and the sent-off one stays where
    ///      he was.
    #[test]
    fn an_injured_player_keeps_his_line_while_it_has_a_place_for_him() {
        let mut state = kick_off();
        state.test_send_off("h_mid0");
        state.take_off_injured(Side::Home, "h_mid1");

        change_to(&mut state, "4-3-3");

        assert_eq!(line_of(&state, "h_mid0"), Some(Position::Midfielder));
        assert_eq!(line_of(&state, "h_mid1"), Some(Position::Midfielder));
    }
}

#[cfg(test)]
mod can_come_on_tests {
    use crate::live_match::{LiveMatchState, MatchCommand, MatchPhase};
    use crate::test_support::{full_side, keeper_match_config, player};
    use crate::types::{Position, Side};

    fn with_two_reserves() -> LiveMatchState {
        LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![
                player("h_sub_gk", Position::Goalkeeper),
                player("h_sub_def", Position::Defender),
            ],
            vec![],
            true,
        )
    }

    /// Given a side that has brought one of its two reserves on,
    /// When a snapshot is taken,
    /// Then the other may come on, and not the player who was taken off and sits beside him.
    #[test]
    fn a_player_taken_off_may_not_come_on_again() {
        let mut state = with_two_reserves();
        state
            .apply_command(MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_def0".into(),
                player_on_id: "h_sub_def".into(),
            })
            .unwrap();

        assert_eq!(state.snapshot().home_can_come_on, ["h_sub_gk"]);
    }

    /// Given a side with reserves that has used its substitutions, whose extra time is over, or
    ///       whose match is over,
    /// When a snapshot is taken,
    /// Then nobody may come on.
    #[test]
    fn nobody_may_come_on_once_no_substitution_can_be_made() {
        let mut used_up = with_two_reserves();
        used_up.home_subs_made = used_up.max_subs;
        let mut before_a_shootout = with_two_reserves();
        before_a_shootout.test_set_phase(MatchPhase::ExtraTimeEnd);
        let mut finished = with_two_reserves();
        finished.test_set_phase(MatchPhase::Finished);

        for state in [used_up, before_a_shootout, finished] {
            assert!(state.snapshot().home_can_come_on.is_empty());
        }
    }

    /// Given a match that is finished, or that full time has decided, with a side's keeper off,
    /// When its manager brings a reserve on, puts an outfielder in goal or changes the shape,
    /// Then each is refused because the match is over, and both sides stay as they were.
    #[test]
    fn a_match_that_is_over_takes_no_change() {
        for phase in [MatchPhase::Finished, MatchPhase::FullTime] {
            let mut state = with_two_reserves();
            state.test_set_score(1, 0);
            state.test_send_off("h_gk");
            state.test_set_phase(phase);
            let before = format!("{:?}", state.team(Side::Home));
            let changes = [
                MatchCommand::Substitute {
                    side: Side::Home,
                    player_off_id: "h_def0".into(),
                    player_on_id: "h_sub_def".into(),
                },
                MatchCommand::PutInGoal {
                    side: Side::Home,
                    player_id: "h_def0".into(),
                },
                MatchCommand::ChangeFormation {
                    side: Side::Home,
                    formation: "3-5-2".into(),
                },
            ];

            for change in changes {
                let refused = state.apply_command(change).err();
                assert_eq!(
                    refused.as_deref(),
                    Some("be.error.liveMatch.matchOver"),
                    "{phase:?}"
                );
            }

            assert_eq!(format!("{:?}", state.team(Side::Home)), before);
            assert!(state.substitutions.is_empty());
        }
    }
}
