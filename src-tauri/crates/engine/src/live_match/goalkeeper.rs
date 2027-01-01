//! Who keeps goal for a side, and how an outfield player comes to.

use super::{LiveMatchState, MatchCommand, MatchPhase};
use crate::types::{PlayerData, PlayerRole, Position, Side};

/// Who is in goal when a substitute comes on.
#[derive(Clone, Copy)]
pub(super) struct InGoal<'a> {
    pub(super) id: &'a str,
    pub(super) is_a_stand_in: bool,
}

impl LiveMatchState {
    /// The goalkeeper `side` has on the pitch: its own, a reserve who came on, or an outfielder
    /// put in goal.
    pub(crate) fn keeper_on_the_pitch(&self, side: Side) -> Option<&PlayerData> {
        self.team_ref(side).players.iter().find(|player| {
            player.position == Position::Goalkeeper && !self.off_the_pitch.contains(&player.id)
        })
    }

    pub(super) fn both_goals_are_kept(&self) -> bool {
        [Side::Home, Side::Away]
            .into_iter()
            .all(|side| self.keeper_on_the_pitch(side).is_some())
    }

    /// Whether `side` has to put somebody in goal before the match can go on: what `step_minute`
    /// refuses to go on without.
    pub fn needs_a_keeper(&self, side: Side) -> bool {
        self.phase != MatchPhase::PreKickOff
            && self.has_more_to_play()
            && self.keeper_on_the_pitch(side).is_none()
    }

    /// Put a player of the outfield in goal, with the attributes he has. He changes places with
    /// the keeper who left: he takes the keeper's slot, and the gap is in the line he came from.
    pub(super) fn put_in_goal(&mut self, side: Side, player_id: &str) -> Result<(), String> {
        if !self.is_on_the_pitch(side, player_id) {
            return Err("be.error.liveMatch.playerNotOnPitch".into());
        }
        if self.keeper_on_the_pitch(side).is_some() {
            return Err("be.error.liveMatch.keeperAlreadyOn".into());
        }
        let players = &self.team_ref(side).players;
        let index = players
            .iter()
            .position(|player| player.id == player_id)
            .ok_or("be.error.liveMatch.playerNotOnPitch")?;
        let line = players[index].position;
        let is_a_goalkeeper = self.goalkeepers_in_the_outfield.contains(player_id);

        let mut goal = index;
        if let Some((keepers_slot, keeper_id)) =
            self.change_places_with_the_departed_keeper(side, index, line)
        {
            goal = keepers_slot;
            if is_a_goalkeeper {
                // He is there to stay, so no place is kept for him.
                self.place_of_the_stand_in.remove(&side);
            } else {
                self.place_of_the_stand_in.insert(side, keeper_id);
            }
        }
        let rated_as = if is_a_goalkeeper {
            Position::Goalkeeper
        } else {
            line
        };
        self.rated_as
            .entry(player_id.to_string())
            .or_insert(rated_as);
        self.move_to_line(side, goal, Position::Goalkeeper);
        self.clear_formation_slots(side);
        Ok(())
    }

    /// The player at `index`, who is to keep goal, takes the slot of the keeper who left the pitch,
    /// and that keeper is listed at `index`, in `line`, where the gap now is. Says which slot it
    /// was and whose; `None` when no keeper who left is listed.
    fn change_places_with_the_departed_keeper(
        &mut self,
        side: Side,
        index: usize,
        line: Position,
    ) -> Option<(usize, String)> {
        let players = &mut self.team_mut(side).players;
        let goal = players.iter().enumerate().position(|(listed_at, player)| {
            listed_at != index && player.position == Position::Goalkeeper
        })?;
        let keeper_id = players[goal].id.clone();
        players[goal].position = line;
        players.swap(goal, index);
        self.rated_as
            .entry(keeper_id.clone())
            .or_insert(Position::Goalkeeper);
        Some((goal, keeper_id))
    }

    /// The goalkeeper who has just come on at `index` for a player of `line` takes a goal nobody
    /// was in. He is there to stay, so no place is kept for a stand-in.
    pub(super) fn take_the_empty_goal(&mut self, side: Side, index: usize, line: Position) {
        self.change_places_with_the_departed_keeper(side, index, line);
        self.place_of_the_stand_in.remove(&side);
    }

    /// The order that puts somebody from the outfield in goal while `side` has nobody there: the
    /// best on handling, reflexes and positioning together, the first by id of equals. `None` with
    /// a keeper on, or with nobody left on the pitch.
    pub fn order_a_stand_in(&self, side: Side) -> Option<MatchCommand> {
        if self.keeper_on_the_pitch(side).is_some() {
            return None;
        }
        let in_goal = |player: &PlayerData| {
            u16::from(player.handling) + u16::from(player.reflexes) + u16::from(player.positioning)
        };
        self.team_ref(side)
            .players
            .iter()
            .filter(|player| self.is_on_the_pitch(side, &player.id))
            .min_by(|a, b| in_goal(b).cmp(&in_goal(a)).then_with(|| a.id.cmp(&b.id)))
            .map(|best| MatchCommand::PutInGoal {
                side,
                player_id: best.id.clone(),
            })
    }

    /// `stand_in` hands the goal to the goalkeeper who has just come on at `keeper_index` for a
    /// player of `line`, and goes back to the place he left. The keeper who left the pitch was
    /// listed there, and is now listed where the goalkeeper came on, so that is where the gap is.
    /// When somebody has already filled the place, the stand-in takes the one the goalkeeper came
    /// on for.
    pub(super) fn leave_goal_for(
        &mut self,
        side: Side,
        stand_in: &str,
        keeper_index: usize,
        line: Position,
    ) {
        let his_place = self.place_of_the_stand_in.remove(&side);
        let players = &mut self.team_mut(side).players;
        let Some(goal) = players.iter().position(|player| player.id == stand_in) else {
            return;
        };
        players.swap(goal, keeper_index);
        let his_place = players
            .iter()
            .position(|player| his_place.as_ref() == Some(&player.id));
        let Some(place) = his_place else {
            self.move_to_line(side, keeper_index, line);
            return;
        };
        let his_line = players[place].position;
        players[place].position = line;
        players.swap(place, keeper_index);
        self.move_to_line(side, place, his_line);
    }

    /// The player at `index` plays in `line` from now on, on the Standard role if his slot there
    /// does not admit the one he has.
    fn move_to_line(&mut self, side: Side, index: usize, line: Position) {
        let role = self.team_ref(side).players[index].role;
        let keeps_his_role = self.slot_admits_role(side, index, line, role);
        let player = &mut self.team_mut(side).players[index];
        player.position = line;
        if !keeps_his_role {
            player.role = PlayerRole::Standard;
        }
    }

    /// Everyone who is rated in another line than the one he is listed in, each in that line.
    pub(super) fn players_rated_in_another_line(&self) -> Vec<PlayerData> {
        self.squad(Side::Home)
            .chain(self.squad(Side::Away))
            .filter_map(|player| {
                let line = *self.rated_as.get(&player.id)?;
                Some(PlayerData {
                    position: line,
                    ..player.clone()
                })
            })
            .collect()
    }

    /// `keeper_id`, who is in goal, as a substitution sees him.
    pub(super) fn in_goal<'a>(&self, keeper_id: &'a str) -> InGoal<'a> {
        InGoal {
            id: keeper_id,
            is_a_stand_in: self.is_a_stand_in(keeper_id),
        }
    }

    /// Whether `player_id`, who is in goal, is an outfielder put there.
    pub(super) fn is_a_stand_in(&self, player_id: &str) -> bool {
        self.rated_as
            .get(player_id)
            .is_some_and(|line| *line != Position::Goalkeeper)
    }
}

/// `player`, or his entry in `moved` when he is among them.
pub(super) fn as_he_was<'a>(moved: &'a [PlayerData], player: &'a PlayerData) -> &'a PlayerData {
    moved
        .iter()
        .find(|as_he_was| as_he_was.id == player.id)
        .unwrap_or(player)
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::{StdRng, Xoshiro256PlusPlus};

    use crate::event::EventType;
    use crate::live_match::{LiveMatchState, MatchCommand, MatchPhase};
    use crate::test_support::{full_side, keeper_match_config, player};
    use crate::types::{MatchConfig, PlayerRole, Position, Side, Zone};

    fn kick_off() -> LiveMatchState {
        LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![player("h_sub_gk", Position::Goalkeeper)],
            vec![],
            false,
        )
    }

    fn put_in_goal(state: &mut LiveMatchState, player_id: &str) -> Result<(), String> {
        state.apply_command(MatchCommand::PutInGoal {
            side: Side::Home,
            player_id: player_id.into(),
        })
    }

    /// Given a side whose keeper is off, by a red card or injured, in play or in a shootout,
    /// When the next minute is to be played,
    /// Then it is refused, with the clock, the events and the dice as they were; and once somebody
    ///      is in goal it is played.
    #[test]
    fn no_minute_is_played_without_a_goalkeeper() {
        for phase in [MatchPhase::FirstHalf, MatchPhase::PenaltyShootout] {
            for injured in [false, true] {
                let mut state = kick_off();
                let mut rng = Xoshiro256PlusPlus::seed_from_u64(1843);
                state.step_minute(&mut rng).unwrap();
                state.step_minute(&mut rng).unwrap();
                state.test_set_phase(phase);
                state.begin_penalty_shootout();
                if injured {
                    state.take_off_injured(Side::Home, "h_gk");
                } else {
                    state.test_send_off("h_gk");
                }
                let before = (state.minute(), state.events.len(), rng.clone());

                let refused = state.step_minute(&mut rng);

                assert_eq!(
                    refused.err().as_deref(),
                    Some("be.error.liveMatch.noKeeper"),
                    "{phase:?}"
                );
                assert_eq!((state.minute(), state.events.len(), rng.clone()), before);
                assert_eq!(state.phase(), phase);
                put_in_goal(&mut state, "h_def0").unwrap();
                assert!(state.step_minute(&mut rng).is_ok());
            }
        }
    }

    /// Given a side whose keeper is off at an interval, at full time before extra time, or at the
    ///       end of extra time before a shootout,
    /// When the match is to go on,
    /// Then it is refused there, before the next period begins; and once somebody is in goal it
    ///      goes on.
    #[test]
    fn no_interval_ends_without_a_goalkeeper() {
        for phase in [
            MatchPhase::HalfTime,
            MatchPhase::FullTime,
            MatchPhase::ExtraTimeHalfTime,
            MatchPhase::ExtraTimeEnd,
        ] {
            let mut state = kick_off();
            state.allows_extra_time = true;
            let mut rng = StdRng::seed_from_u64(1843);
            state.test_set_phase(phase);
            state.test_send_off("h_gk");

            assert!(state.step_minute(&mut rng).is_err(), "{phase:?}");
            assert_eq!(state.phase(), phase);
            put_in_goal(&mut state, "h_def0").unwrap();
            assert!(state.step_minute(&mut rng).is_ok(), "{phase:?}");
            assert_ne!(state.phase(), phase);
        }
    }

    /// Given a side whose keeper is off,
    /// When a snapshot is taken, and another once an outfielder is in goal,
    /// Then the first says that side needs somebody in goal and the other side does not, and the
    ///      second says neither does.
    #[test]
    fn a_snapshot_says_which_side_needs_a_goalkeeper() {
        let mut state = kick_off();
        state.step_minute(&mut StdRng::seed_from_u64(1843)).unwrap();
        state.take_off_injured(Side::Home, "h_gk");
        let needs_one = |state: &LiveMatchState| {
            let snapshot = state.snapshot();
            (snapshot.home_needs_keeper, snapshot.away_needs_keeper)
        };

        assert_eq!(needs_one(&state), (true, false));
        put_in_goal(&mut state, "h_def0").unwrap();
        assert_eq!(needs_one(&state), (false, false));
    }

    /// Given a side whose keeper went off just before a final whistle that decided the match, in
    ///       normal time or in extra time,
    /// When the match is to be ended,
    /// Then it ends: nobody has to go in goal for that.
    #[test]
    fn a_decided_match_ends_with_an_empty_goal() {
        for phase in [MatchPhase::FullTime, MatchPhase::ExtraTimeEnd] {
            let mut state = kick_off();
            state.allows_extra_time = true;
            state.test_set_phase(phase);
            state.test_set_score(1, 0);
            state.test_send_off("h_gk");

            assert!(!state.needs_a_keeper(Side::Home));
            let last = state.step_minute(&mut StdRng::seed_from_u64(1843)).unwrap();

            assert!(last.is_finished, "{phase:?}");
        }
    }

    /// Every foul is a red card, and none gives a penalty.
    fn every_foul_a_red_card() -> MatchConfig {
        MatchConfig {
            foul_probability: 10.0,
            yellow_card_probability: 10.0,
            red_card_probability: 1.0,
            penalty_probability: 0.0,
            injury_probability: 0.0,
            ..MatchConfig::default()
        }
    }

    /// A match whose away side has its keeper and two forwards, so that the keeper is often the
    /// one who tackles, and fouls.
    fn keeper_among_the_tacklers() -> LiveMatchState {
        let mut away = full_side("a");
        away.players
            .retain(|player| matches!(player.position, Position::Goalkeeper | Position::Forward));
        LiveMatchState::new(
            full_side("h"),
            away,
            every_foul_a_red_card(),
            vec![],
            vec![],
            false,
        )
    }

    /// Given a keeper sent off in the middle of a minute, over many matches,
    /// When the rest of that minute is played,
    /// Then nothing more happens in it: no shot meets an outfielder nobody put in goal.
    #[test]
    fn a_minute_ends_when_a_goalkeeper_is_sent_off() {
        let mut dismissals = 0;
        for seed in 0..200 {
            let mut state = keeper_among_the_tacklers();
            let mut rng = StdRng::seed_from_u64(seed);
            while !state.is_finished() {
                // `step_minute` would abandon a match with a side this small.
                let minute = state.play_phase(&mut rng);
                if state.is_on_the_pitch(Side::Away, "a_gk") {
                    continue;
                }
                let after_the_card: Vec<EventType> = minute
                    .events
                    .iter()
                    .skip_while(|event| {
                        event.player_id.as_deref() != Some("a_gk")
                            || event.event_type != EventType::RedCard
                    })
                    .skip(1)
                    .map(|event| event.event_type.clone())
                    .filter(|event| !matches!(event, EventType::HalfTime | EventType::FullTime))
                    .collect();
                assert!(after_the_card.is_empty(), "seed {seed}: {after_the_card:?}");
                dismissals += 1;
                break;
            }
        }
        assert!(dismissals > 100, "only {dismissals} keepers were sent off");
    }

    /// Given a keeper sent off for a foul in his own box that gives no penalty,
    /// When the attack he stopped would end in a shot,
    /// Then there is no shot: nobody is in goal to face it.
    #[test]
    fn no_shot_is_taken_at_an_empty_goal_after_a_foul_in_the_box() {
        let mut dismissals = 0;
        for seed in 0..1000 {
            let mut state = keeper_among_the_tacklers();
            state.test_send_off("a_fwd0");
            state.test_send_off("a_fwd1");
            state.possession = Side::Home;
            state.ball_zone = Zone::attacking_box(Side::Home);
            let mut rng = StdRng::seed_from_u64(seed);

            let events = state.resolve_action(10, &mut rng);

            if !state.is_on_the_pitch(Side::Away, "a_gk") {
                let last = events.last().map(|event| event.event_type.clone());
                assert_eq!(last, Some(EventType::RedCard), "seed {seed}");
                dismissals += 1;
            }
        }
        assert!(dismissals > 10, "only {dismissals} keepers were sent off");
    }

    /// Given a side whose keeper is off, by a red card or injured, and a midfielder on a midfield
    /// role with a reflex of his own,
    /// When he is put in goal,
    /// Then he keeps goal from the keeper's slot with his own attributes, on the Standard role,
    ///      and the gap is in the midfield he left.
    #[test]
    fn an_outfielder_takes_the_keepers_slot_with_his_own_attributes() {
        for injured in [false, true] {
            let mut state = kick_off();
            state.home.players[6].role = PlayerRole::BoxToBox;
            state.home.players[6].reflexes = 23;
            if injured {
                state.take_off_injured(Side::Home, "h_gk");
            } else {
                state.test_send_off("h_gk");
            }

            assert_eq!(put_in_goal(&mut state, "h_mid1"), Ok(()));

            let keeper = state.keeper_on_the_pitch(Side::Home).expect("a keeper");
            assert_eq!(
                (keeper.id.as_str(), keeper.reflexes, keeper.role),
                ("h_mid1", 23, PlayerRole::Standard)
            );
            let players = &state.team(Side::Home).players;
            assert_eq!(players[0].id, "h_mid1");
            assert_eq!(
                (players[6].id.as_str(), players[6].position),
                ("h_gk", Position::Midfielder)
            );
            assert!(
                state.effective_midfield(Side::Home)
                    < kick_off().effective_midfield(Side::Home) * 0.8
            );
        }
    }

    /// Given a side without a keeper, whose best three in goal are a forward who is off injured,
    ///       then two midfielders with the same total from different attributes,
    /// When a stand-in is asked for,
    /// Then it is the midfielder first by id, though the other comes first in the eleven; and with
    ///      a keeper on, nobody.
    #[test]
    fn the_stand_in_is_the_best_on_the_pitch_at_keeping_goal() {
        let ordered = |state: &LiveMatchState| match state.order_a_stand_in(Side::Home) {
            Some(MatchCommand::PutInGoal { player_id, .. }) => Some(player_id),
            _ => None,
        };
        let mut state = kick_off();
        assert_eq!(ordered(&state), None);
        state.home.players.swap(6, 7);
        for (index, reflexes, handling) in [(6, 90, 70), (7, 70, 90), (9, 99, 99)] {
            state.home.players[index].reflexes = reflexes;
            state.home.players[index].handling = handling;
        }
        state.take_off_injured(Side::Home, "h_fwd0");
        state.test_send_off("h_gk");

        assert_eq!(ordered(&state), Some("h_mid1".to_string()));
    }

    /// Given a side whose keeper is on the pitch,
    /// When an outfielder is to go in goal,
    /// Then it is refused and nobody moves.
    #[test]
    fn nobody_goes_in_goal_while_a_keeper_is_on() {
        let mut state = kick_off();

        assert_eq!(
            put_in_goal(&mut state, "h_mid1"),
            Err("be.error.liveMatch.keeperAlreadyOn".to_string())
        );

        assert_eq!(state.team(Side::Home).players[6].id, "h_mid1");
        assert_eq!(
            state.team(Side::Home).players[6].position,
            Position::Midfielder
        );
    }

    /// Given a side without a keeper,
    /// When a player who is not on its pitch is to go in goal (sent off, off injured, on the
    /// bench, or of the other side),
    /// Then it is refused and the goal stays empty.
    #[test]
    fn a_player_off_the_pitch_cannot_go_in_goal() {
        let mut state = kick_off();
        state.test_send_off("h_gk");
        state.test_send_off("h_mid0");
        state.take_off_injured(Side::Home, "h_mid1");

        for absent in ["h_gk", "h_mid0", "h_mid1", "h_sub_gk", "a_mid0"] {
            assert_eq!(
                put_in_goal(&mut state, absent),
                Err("be.error.liveMatch.playerNotOnPitch".to_string()),
                "{absent}"
            );
        }
        assert!(state.keeper_on_the_pitch(Side::Home).is_none());
    }

    /// Bring `on` on for `off`, checking that the question asked first gives where he then plays.
    fn substitute(state: &mut LiveMatchState, off: &str, on: &str) -> Position {
        let predicted = state.arrivals_in_order(Side::Home, &[(off, on)]);
        state
            .apply_command(MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: off.into(),
                player_on_id: on.into(),
            })
            .unwrap();
        let players = &state.team(Side::Home).players;
        let slot = players.iter().position(|player| player.id == on).unwrap();
        let predicted = predicted[0].as_ref().unwrap();
        assert_eq!(
            (predicted.slot_index, predicted.position),
            (slot, players[slot].position)
        );
        players[slot].position
    }

    fn keepers(state: &LiveMatchState) -> Vec<&str> {
        let players = &state.team(Side::Home).players;
        players
            .iter()
            .filter(|player| player.position == Position::Goalkeeper)
            .map(|player| player.id.as_str())
            .collect()
    }

    /// Given a defender in goal for an injured keeper,
    /// When an outfielder comes on for the injured keeper,
    /// Then he takes the defender's old place and the defender stays in goal: a side never has
    ///      two keepers.
    #[test]
    fn an_outfielder_for_the_injured_keeper_fills_the_place_the_stand_in_left() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_sub_def", Position::Defender));
        state.take_off_injured(Side::Home, "h_gk");
        put_in_goal(&mut state, "h_def0").unwrap();

        let plays = substitute(&mut state, "h_gk", "h_sub_def");

        assert_eq!(plays, Position::Defender);
        assert_eq!(keepers(&state), ["h_def0"]);
        assert_eq!(state.team(Side::Home).players[1].id, "h_sub_def");
    }

    /// Given a defender in goal for an injured keeper,
    /// When the reserve keeper comes on for the injured keeper,
    /// Then the reserve is in goal and the defender is back in his own place.
    #[test]
    fn a_reserve_keeper_for_the_injured_one_sends_the_stand_in_back_to_his_place() {
        let mut state = kick_off();
        state.take_off_injured(Side::Home, "h_gk");
        put_in_goal(&mut state, "h_def0").unwrap();

        substitute(&mut state, "h_gk", "h_sub_gk");

        assert_eq!(keepers(&state), ["h_sub_gk"]);
        let players = &state.team(Side::Home).players;
        assert_eq!(players[0].id, "h_sub_gk");
        assert_eq!(
            (players[1].id.as_str(), players[1].position),
            ("h_def0", Position::Defender)
        );
    }

    /// Given a defender in goal for an injured keeper, and a plan that brings the reserve keeper on
    ///       for the injured one and then a midfielder on for the defender,
    /// When the plan is asked about, and then made,
    /// Then both give the midfielder the defender's place, for the defender is back in it.
    #[test]
    fn a_plan_knows_the_stand_in_has_left_the_goal() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_sub_mid", Position::Midfielder));
        state.take_off_injured(Side::Home, "h_gk");
        put_in_goal(&mut state, "h_def0").unwrap();
        let plan = [("h_gk", "h_sub_gk"), ("h_def0", "h_sub_mid")];

        let predicted = state.arrivals_in_order(Side::Home, &plan);
        for (off, on) in plan {
            substitute(&mut state, off, on);
        }

        let last = predicted[1].as_ref().unwrap();
        assert_eq!((last.slot_index, last.position), (1, Position::Defender));
        let made = &state.team(Side::Home).players[1];
        assert_eq!(
            (made.id.as_str(), made.position),
            ("h_sub_mid", Position::Defender)
        );
    }

    /// Given a defender in goal for a keeper sent off, and a reserve keeper on the bench,
    /// When the manager brings the reserve on for the defender, or for a forward,
    /// Then the reserve is in goal.
    #[test]
    fn a_reserve_keeper_takes_the_goal_whoever_makes_way() {
        for off in ["h_def0", "h_fwd0"] {
            let mut state = kick_off();
            state.test_send_off("h_gk");
            put_in_goal(&mut state, "h_def0").unwrap();

            substitute(&mut state, off, "h_sub_gk");

            assert_eq!(keepers(&state), ["h_sub_gk"], "for {off}");
        }
    }

    /// Given an injured keeper whose goal is still empty,
    /// When the reserve keeper comes on for a forward,
    /// Then he takes the keeper's slot, and the answer asked beforehand names it.
    #[test]
    fn a_reserve_keeper_for_a_forward_is_told_he_takes_the_empty_goal() {
        let mut state = kick_off();
        state.take_off_injured(Side::Home, "h_gk");

        let plays = substitute(&mut state, "h_fwd0", "h_sub_gk");

        assert_eq!(plays, Position::Goalkeeper);
        assert_eq!(state.team(Side::Home).players[0].id, "h_sub_gk");
    }

    /// Given a defender in goal for a keeper who is off, by a red card or injured,
    /// When the reserve keeper comes on for a forward,
    /// Then the defender is back in his own place, and the gap is up front, where the forward was;
    ///      and whoever comes on for the injured keeper fills it.
    #[test]
    fn a_reserve_keeper_for_a_forward_leaves_the_gap_up_front() {
        for injured in [false, true] {
            let mut state = kick_off();
            state
                .home_bench
                .push(player("h_sub_fwd", Position::Forward));
            if injured {
                state.take_off_injured(Side::Home, "h_gk");
            } else {
                state.test_send_off("h_gk");
            }
            put_in_goal(&mut state, "h_def1").unwrap();

            substitute(&mut state, "h_fwd0", "h_sub_gk");

            let listed = |index: usize| {
                let player = &state.team(Side::Home).players[index];
                (player.id.as_str(), player.position)
            };
            assert_eq!(listed(0), ("h_sub_gk", Position::Goalkeeper));
            assert_eq!(listed(2), ("h_def1", Position::Defender));
            assert_eq!(listed(9), ("h_gk", Position::Forward));
            if injured {
                let plays = substitute(&mut state, "h_gk", "h_sub_fwd");
                assert_eq!(plays, Position::Forward);
            }
        }
    }

    /// Given a defender in goal for a keeper sent off, and a plan that brings the reserve keeper on
    ///       for a forward and then a midfielder on for the defender,
    /// When the plan is asked about,
    /// Then the midfielder would play in the defender's own place.
    #[test]
    fn a_plan_knows_the_stand_in_goes_back_to_the_place_he_left() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_sub_mid", Position::Midfielder));
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_def1").unwrap();

        let plan = [("h_fwd0", "h_sub_gk"), ("h_def1", "h_sub_mid")];
        let predicted = state.arrivals_in_order(Side::Home, &plan);

        let last = predicted[1].as_ref().unwrap();
        assert_eq!((last.slot_index, last.position), (2, Position::Defender));
    }

    /// Given a defender in goal for a keeper sent off, and a midfielder who then comes on for him,
    /// When the reserve keeper comes on for a forward,
    /// Then the midfielder was a stand-in too: the reserve has the goal, he fills the place in the
    ///      back line, and he is rated as a midfielder.
    #[test]
    fn an_outfielder_who_comes_on_in_goal_is_a_stand_in() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_sub_mid", Position::Midfielder));
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_def1").unwrap();
        substitute(&mut state, "h_def1", "h_sub_mid");
        assert_eq!(keepers(&state), ["h_sub_mid"]);

        substitute(&mut state, "h_fwd0", "h_sub_gk");

        assert_eq!(keepers(&state), ["h_sub_gk"]);
        let filled = &state.team(Side::Home).players[2];
        assert_eq!(
            (filled.id.as_str(), filled.position),
            ("h_sub_mid", Position::Defender)
        );
        let moved = state.players_rated_in_another_line();
        assert_eq!(
            super::as_he_was(&moved, filled).position,
            Position::Midfielder
        );
    }

    /// The line `player_id` is rated in if the match ended now.
    fn rated_line(state: &LiveMatchState, player_id: &str) -> Position {
        let moved = state.players_rated_in_another_line();
        let player = state
            .squad(Side::Home)
            .find(|player| player.id == player_id)
            .unwrap();
        super::as_he_was(&moved, player).position
    }

    /// A side whose reserve keeper came on for a defender, with its own keeper still in goal, and a
    /// third keeper on the bench.
    fn with_the_reserve_keeper_in_defence() -> LiveMatchState {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_third_gk", Position::Goalkeeper));
        let plays = substitute(&mut state, "h_def0", "h_sub_gk");
        assert_eq!(plays, Position::Defender);
        state
    }

    /// Given a reserve keeper who came on for a defender and plays in defence,
    /// When the players are rated,
    /// Then he is rated as the defender he played as.
    #[test]
    fn a_goalkeeper_in_the_outfield_is_rated_in_the_line_he_plays_in() {
        let state = with_the_reserve_keeper_in_defence();

        assert_eq!(rated_line(&state, "h_sub_gk"), Position::Defender);
    }

    /// Given a reserve keeper playing in defence who goes in goal for a keeper sent off,
    /// When a third keeper comes on for a forward,
    /// Then the reserve keeps the goal, as the goalkeeper he is and is rated as, and the third keeper
    ///      plays up front.
    #[test]
    fn a_goalkeeper_from_the_outfield_keeps_the_goal() {
        let mut state = with_the_reserve_keeper_in_defence();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_sub_gk").unwrap();

        let plays = substitute(&mut state, "h_fwd0", "h_third_gk");

        assert_eq!(plays, Position::Forward);
        assert_eq!(keepers(&state), ["h_sub_gk"]);
        assert_eq!(rated_line(&state, "h_sub_gk"), Position::Goalkeeper);
    }

    /// Given a reserve keeper swapped into defence before kick-off, who goes in goal for a keeper
    ///       sent off,
    /// When another keeper comes on for a forward,
    /// Then the reserve keeps the goal and is rated as a goalkeeper, as one who came on in play does.
    #[test]
    fn a_goalkeeper_swapped_into_defence_before_kick_off_keeps_the_goal() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_third_gk", Position::Goalkeeper));
        state
            .apply_command(MatchCommand::PreMatchSwap {
                side: Side::Home,
                player_off_id: "h_def0".into(),
                player_on_id: "h_sub_gk".into(),
            })
            .unwrap();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_sub_gk").unwrap();

        let plays = substitute(&mut state, "h_fwd0", "h_third_gk");

        assert_eq!(plays, Position::Forward);
        assert_eq!(keepers(&state), ["h_sub_gk"]);
        assert_eq!(rated_line(&state, "h_sub_gk"), Position::Goalkeeper);
    }

    /// Given a reserve keeper who went from defence into goal for a keeper sent off, and a defender
    ///       then off injured,
    /// When the side changes to a back three with one place left in it,
    /// Then the place waits for the injured defender's substitute: nobody comes back from goal to it.
    #[test]
    fn no_place_is_kept_for_a_goalkeeper_from_the_outfield() {
        let mut state = with_the_reserve_keeper_in_defence();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_sub_gk").unwrap();
        state.take_off_injured(Side::Home, "h_def1");

        state.apply_formation(Side::Home, "3-5-2");

        let players = &state.team(Side::Home).players;
        let injured = players.iter().find(|player| player.id == "h_def1").unwrap();
        assert_eq!(injured.position, Position::Defender);
    }

    /// Given a defender in goal for a keeper sent off, and a plan that brings a midfielder on for
    ///       him and then the reserve keeper on for a forward,
    /// When the plan is asked about,
    /// Then the reserve would be in goal.
    #[test]
    fn a_plan_knows_an_outfielder_it_brings_on_in_goal_is_a_stand_in() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_sub_mid", Position::Midfielder));
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_def1").unwrap();

        let plan = [("h_def1", "h_sub_mid"), ("h_fwd0", "h_sub_gk")];
        let predicted = state.arrivals_in_order(Side::Home, &plan);

        assert_eq!(
            predicted[1].as_ref().unwrap().position,
            Position::Goalkeeper
        );
    }

    /// Given a midfielder in goal for a keeper sent off, in a side that then changes to 4-3-3,
    /// When the reserve keeper comes on for a defender,
    /// Then the midfielder goes where the new shape is short, and the gap is in the back line.
    #[test]
    fn a_stand_in_goes_back_to_a_place_the_new_shape_has() {
        let mut state = kick_off();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_mid0").unwrap();
        state.apply_formation(Side::Home, "4-3-3");

        substitute(&mut state, "h_def0", "h_sub_gk");

        let players = &state.team(Side::Home).players;
        let line_of = |id: &str| {
            let player = players.iter().find(|player| player.id == id).unwrap();
            player.position
        };
        assert_eq!(line_of("h_mid0"), Position::Forward);
        assert_eq!(line_of("h_gk"), Position::Defender);
    }

    /// The player listed at `index` of the home eleven, and his line.
    fn listed(state: &LiveMatchState, index: usize) -> (&str, Position) {
        let player = &state.team(Side::Home).players[index];
        (player.id.as_str(), player.position)
    }

    /// Given an injured keeper and nobody in goal yet,
    /// When the reserve keeper comes on for a forward, and a forward then for the injured keeper,
    /// Then the reserve has the keeper's slot, the injured keeper is listed where the forward was
    ///      and still rated as a keeper, and the second substitute plays there.
    #[test]
    fn a_reserve_keeper_for_a_forward_takes_the_empty_goals_slot() {
        let mut state = kick_off();
        state
            .home_bench
            .push(player("h_sub_fwd", Position::Forward));
        state.take_off_injured(Side::Home, "h_gk");

        substitute(&mut state, "h_fwd0", "h_sub_gk");

        assert_eq!(listed(&state, 0), ("h_sub_gk", Position::Goalkeeper));
        assert_eq!(listed(&state, 9), ("h_gk", Position::Forward));
        assert_eq!(rated_line(&state, "h_gk"), Position::Goalkeeper);
        substitute(&mut state, "h_gk", "h_sub_fwd");
        assert_eq!(listed(&state, 9), ("h_sub_fwd", Position::Forward));
    }

    /// Given a keeper sent off whose reserve came on for a forward with nobody in goal,
    /// When the side changes to 4-3-3,
    /// Then the reserve is in the first slot and the four defenders in the next four.
    #[test]
    fn a_new_shape_keeps_its_slots_after_a_reserve_took_an_empty_goal() {
        let mut state = kick_off();
        state.test_send_off("h_gk");
        substitute(&mut state, "h_fwd0", "h_sub_gk");

        state.apply_formation(Side::Home, "4-3-3");

        assert_eq!(listed(&state, 0), ("h_sub_gk", Position::Goalkeeper));
        for index in 1..=4 {
            assert_eq!(listed(&state, index).1, Position::Defender, "slot {index}");
        }
    }

    /// Given a keeper sent off and a defender who went in goal for him sent off too,
    /// When the reserve keeper comes on for a forward and the side changes to 3-5-2,
    /// Then the first keeper stays listed in defence: no outfielder in goal is to come back there.
    #[test]
    fn no_place_is_kept_for_a_stand_in_who_was_sent_off() {
        let mut state = kick_off();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_def1").unwrap();
        state.test_send_off("h_def1");
        substitute(&mut state, "h_fwd0", "h_sub_gk");

        state.apply_formation(Side::Home, "3-5-2");

        let players = &state.team(Side::Home).players;
        let first_keeper = players.iter().find(|player| player.id == "h_gk").unwrap();
        assert_eq!(first_keeper.position, Position::Defender);
    }

    /// Given an injured keeper whose reserve came on for a midfielder instead of for him,
    /// When a defender, or a third keeper, then comes on for the injured keeper,
    /// Then he plays in midfield, where the gap is: the goal is taken.
    #[test]
    fn a_substitute_for_a_keeper_whose_goal_is_taken_plays_in_the_outfield() {
        for (substitute_id, natural) in [
            ("h_sub_def", Position::Defender),
            ("h_sub_gk2", Position::Goalkeeper),
        ] {
            let mut state = kick_off();
            state.home_bench.push(player(substitute_id, natural));
            state.take_off_injured(Side::Home, "h_gk");
            substitute(&mut state, "h_mid0", "h_sub_gk");

            let plays = substitute(&mut state, "h_gk", substitute_id);

            assert_eq!(plays, Position::Midfielder, "{substitute_id}");
            assert_eq!(keepers(&state), ["h_sub_gk"]);
        }
    }

    /// Given a midfielder who goes in goal for a keeper sent off, and so changes places with him,
    /// When the players are rated,
    /// Then the midfielder is rated as a midfielder and the keeper as a keeper.
    #[test]
    fn a_change_of_keeper_does_not_change_what_a_player_is_rated_as() {
        let mut state = kick_off();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_mid0").unwrap();

        let moved = state.players_rated_in_another_line();

        let rated_as: Vec<(&str, Position)> = state
            .squad(Side::Home)
            .map(|player| super::as_he_was(&moved, player))
            .filter(|player| ["h_gk", "h_mid0", "h_def0"].contains(&player.id.as_str()))
            .map(|player| (player.id.as_str(), player.position))
            .collect();
        assert_eq!(
            rated_as,
            [
                ("h_mid0", Position::Midfielder),
                ("h_def0", Position::Defender),
                ("h_gk", Position::Goalkeeper)
            ]
        );
    }

    /// Given a defender who goes in goal for a keeper sent off,
    /// When the side changes shape and back,
    /// Then he stays in goal through both.
    #[test]
    fn a_change_of_shape_leaves_the_stand_in_in_goal() {
        let mut state = kick_off();
        state.test_send_off("h_gk");
        put_in_goal(&mut state, "h_def0").unwrap();

        for (formation, defenders) in [("5-3-2", 4), ("4-4-2", 3)] {
            state.apply_formation(Side::Home, formation);
            let on_the_pitch = state
                .team(Side::Home)
                .players
                .iter()
                .filter(|player| state.is_on_the_pitch(Side::Home, &player.id));
            let in_defence = on_the_pitch.filter(|player| player.position == Position::Defender);
            assert_eq!(in_defence.count(), defenders, "{formation}");
            assert_eq!(
                state.keeper_on_the_pitch(Side::Home).map(|k| k.id.as_str()),
                Some("h_def0"),
                "{formation}"
            );
        }
    }
}
