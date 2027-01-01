use std::cmp::Reverse;

use rand::{Rng, RngExt};

use crate::event::{EventType, MatchEvent};
use crate::shared::{PlayerSnap, pick_penalty_taker};
use crate::types::{PlayerData, Position, Side, Zone};

use super::{
    LiveMatchState, MatchPhase, MinuteResult, PenaltyShootoutState, ShootoutOrderSnapshot,
};

/// The kicks each side has before a level shootout goes to sudden death.
pub const REGULATION_SHOOTOUT_KICKS: u8 = 5;

/// Where a player stands in the automatic shootout order, before penalty skill decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ShootoutPlace {
    First,
    BySkill,
    Last,
}

// ---------------------------------------------------------------------------
// Penalty shootout
// ---------------------------------------------------------------------------

impl LiveMatchState {
    pub(super) fn play_penalty_round<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        let minute = self.current_minute;
        let mut events = Vec::new();

        // Determine which side kicks next (read-only access to penalty_state)
        let kicking_side = if self.penalty_state.home_taken <= self.penalty_state.away_taken {
            Side::Home
        } else {
            Side::Away
        };

        let taker = self.next_shootout_kicker(kicking_side);
        let gk = self.pick_goalkeeper(kicking_side.opposite());

        let shoot_skill = taker.penalty_skill();
        let gk_skill = (gk.reflexes as f64 + gk.handling as f64) / 2.0;

        // Fatigue affects penalty accuracy in shootout
        let taker_condition = self
            .player_conditions
            .get(&taker.id)
            .copied()
            .unwrap_or(50.0);
        let fatigue_factor = (taker_condition / 100.0).clamp(0.7, 1.0);

        let conversion = (0.75 + (shoot_skill - gk_skill) / 300.0) * fatigue_factor;
        let conversion = conversion.clamp(0.55, 0.92);

        let zone = Zone::attacking_box(kicking_side);

        // Now mutate penalty_state
        let scored = rng.random_range(0.0..1.0f64) < conversion;
        if scored {
            let evt = MatchEvent::new(minute, EventType::ShootoutGoal, kicking_side, zone)
                .with_player(&taker.id);
            self.events.push(evt.clone());
            events.push(evt);
            match kicking_side {
                Side::Home => self.penalty_state.home_scored += 1,
                Side::Away => self.penalty_state.away_scored += 1,
            }
        } else {
            let evt = MatchEvent::new(minute, EventType::ShootoutMiss, kicking_side, zone)
                .with_player(&taker.id);
            self.events.push(evt.clone());
            events.push(evt);
        }

        match kicking_side {
            Side::Home => self.penalty_state.home_taken += 1,
            Side::Away => self.penalty_state.away_taken += 1,
        }

        // Level after a completed pair with the regulation kicks taken:
        // every kick from here on is sudden death.
        {
            let ps = &mut self.penalty_state;
            if !ps.sudden_death
                && ps.home_taken >= REGULATION_SHOOTOUT_KICKS
                && ps.home_taken == ps.away_taken
                && ps.home_scored == ps.away_scored
            {
                ps.sudden_death = true;
            }
        }

        // Check if shootout is decided
        let decided = self.check_penalty_decided();
        if decided {
            // The match score stays the regulation/ET score; the shootout
            // tally lives in penalty_state and is reported separately.
            self.phase = super::MatchPhase::Finished;

            let evt = MatchEvent::new(minute, EventType::FullTime, Side::Home, Zone::Midfield);
            self.events.push(evt.clone());
            events.push(evt);
        }

        MinuteResult {
            minute,
            phase: self.phase,
            events,
            home_score: self.home_score,
            away_score: self.away_score,
            possession: kicking_side,
            ball_zone: Zone::Midfield,
            is_finished: self.phase == super::MatchPhase::Finished,
            incidents: Vec::new(),
        }
    }

    /// Fixes both sides' kicking orders for the shootout that is starting now.
    pub(super) fn begin_penalty_shootout(&mut self) {
        let home_order = self.automatic_shootout_order(Side::Home);
        let away_order = self.automatic_shootout_order(Side::Away);
        // A side may use only as many kickers as the side with fewer players on the pitch. The
        // side with more keeps everyone in its order, so its manager can choose who sits out.
        let kickers = home_order.len().min(away_order.len());
        self.penalty_state = PenaltyShootoutState {
            home_order,
            away_order,
            kickers,
            ..PenaltyShootoutState::default()
        };
    }

    /// `side`'s shootout order, while a shootout is on.
    pub fn shootout_order(&self, side: Side) -> Option<ShootoutOrderSnapshot> {
        if self.phase != MatchPhase::PenaltyShootout {
            return None;
        }
        let order = match side {
            Side::Home => &self.penalty_state.home_order,
            Side::Away => &self.penalty_state.away_order,
        };
        Some(ShootoutOrderSnapshot {
            player_ids: order.clone(),
            kickers: u8::try_from(self.penalty_state.kickers).unwrap_or(u8::MAX),
        })
    }

    /// Replaces `side`'s order with a manager's: the same players, reordered, before the first
    /// kick of the shootout.
    pub(super) fn set_shootout_order(
        &mut self,
        side: Side,
        player_ids: Vec<String>,
    ) -> Result<(), String> {
        let ps = &mut self.penalty_state;
        // The home side kicks first, so its count is the shootout's: one home kick taken means
        // the first kick has been taken.
        if self.phase != MatchPhase::PenaltyShootout || ps.home_taken > 0 {
            return Err("be.error.liveMatch.shootoutOrderNotNow".into());
        }
        let order = match side {
            Side::Home => &mut ps.home_order,
            Side::Away => &mut ps.away_order,
        };
        let mut proposed: Vec<&String> = player_ids.iter().collect();
        let mut eligible: Vec<&String> = order.iter().collect();
        proposed.sort();
        eligible.sort();
        if proposed != eligible {
            return Err("be.error.liveMatch.shootoutOrderNotEligible".into());
        }
        *order = player_ids;
        Ok(())
    }

    /// Everyone on the pitch at the final whistle who was not sent off: the designated penalty
    /// taker first, the goalkeeper last, and the rest by the skill the kick uses, best first.
    /// Ties keep the squad's order, so the order is the same every time.
    fn automatic_shootout_order(&self, side: Side) -> Vec<String> {
        let designated = self.set_pieces_ref(side).penalty_taker.as_deref();
        let keeper = self
            .keeper_on_the_pitch(side)
            .map(|keeper| keeper.id.as_str());
        let mut kickers: Vec<&PlayerData> = self
            .team_ref(side)
            .players
            .iter()
            .filter(|player| self.is_on_the_pitch(side, &player.id))
            .collect();
        kickers.sort_by_key(|player| {
            let place = if Some(player.id.as_str()) == designated {
                ShootoutPlace::First
            } else if Some(player.id.as_str()) == keeper {
                ShootoutPlace::Last
            } else {
                ShootoutPlace::BySkill
            };
            let penalty_skill = u16::from(player.shooting) + u16::from(player.composure);
            (place, Reverse(penalty_skill))
        });
        kickers
            .into_iter()
            .map(|player| player.id.clone())
            .collect()
    }

    /// The next kicker in `side`'s order, starting again from the top once everyone has kicked.
    fn next_shootout_kicker(&self, side: Side) -> PlayerSnap {
        let (order, taken) = match side {
            Side::Home => (
                &self.penalty_state.home_order,
                self.penalty_state.home_taken,
            ),
            Side::Away => (
                &self.penalty_state.away_order,
                self.penalty_state.away_taken,
            ),
        };
        // No kickers only when a side has nobody left on the pitch, and then no kick is taken
        // (`step_minute`).
        match self.penalty_state.kickers {
            0 => PlayerSnap::nobody(),
            kickers => order
                .get(usize::from(taken) % kickers)
                .map(|id| self.snap_player_by_id(id, side))
                .unwrap_or_else(PlayerSnap::nobody),
        }
    }

    pub(super) fn check_penalty_decided(&self) -> bool {
        self.penalty_state.decided()
    }

    /// A penalty given in play, after which the side that gave it away has the ball.
    pub(super) fn take_penalty<R: Rng>(
        &mut self,
        minute: u8,
        att_side: Side,
        rng: &mut R,
    ) -> Vec<MatchEvent> {
        let events = self.resolve_in_match_penalty(minute, att_side, rng);
        self.ball_zone = Zone::Midfield;
        self.possession = att_side.opposite();
        events
    }

    pub(crate) fn resolve_in_match_penalty<R: Rng>(
        &mut self,
        minute: u8,
        att_side: Side,
        rng: &mut R,
    ) -> Vec<MatchEvent> {
        let mut events = Vec::new();

        // The designated taker takes it only from the pitch. One who has been sent off or
        // substituted off leaves it to the side's own pick, as a side with no designated taker
        // does. Looking the taker up by id would hand it to them anyway, or to the first
        // player in the squad, usually the goalkeeper.
        let designated = self
            .set_pieces_ref(att_side)
            .penalty_taker
            .clone()
            .filter(|id| self.is_on_the_pitch(att_side, id));
        let taker = match designated {
            Some(id) => self.snap_player_by_id(&id, att_side),
            None => pick_penalty_taker(
                &self.team_ref(att_side).players,
                &self.off_the_pitch,
                &[
                    Position::Forward,
                    Position::Midfielder,
                    Position::Defender,
                    Position::Goalkeeper,
                ],
                rng,
            ),
        };
        let gk = self.goalkeeper_facing(att_side.opposite(), rng);

        let conversion = taker.in_match_penalty_chance(&gk);
        let zone = Zone::attacking_box(att_side);

        if rng.random_range(0.0..1.0f64) < conversion {
            // PenaltyGoal intentionally carries no EventDetail::Goal context: penalty
            // commentary uses its own base key (match.commentary.PenaltyGoal) with no
            // opener/equaliser/... sub-variants. Brace/hat-trick is still detected on
            // the frontend via goal tally, which counts PenaltyGoal events.
            let evt = MatchEvent::new(minute, EventType::PenaltyGoal, att_side, zone)
                .with_player(&taker.id);
            self.events.push(evt.clone());
            events.push(evt);
            self.add_goal(att_side);
        } else {
            let evt = MatchEvent::new(minute, EventType::PenaltyMiss, att_side, zone)
                .with_player(&taker.id);
            self.events.push(evt.clone());
            events.push(evt);
        }

        events
    }
}

impl PenaltyShootoutState {
    /// Whether the shootout has produced a winner after the kick just taken.
    ///
    /// Within the regulation kicks, it is over the moment one side cannot catch up, even
    /// mid-round: its remaining regulation kicks, all scored, would still leave it behind (the
    /// Laws of the Game). In sudden death a round is decided only once both sides have kicked in
    /// it, so the side that kicks second always gets its reply.
    fn decided(&self) -> bool {
        let level_on_kicks = self.home_taken == self.away_taken;
        if self.sudden_death {
            return level_on_kicks && self.home_scored != self.away_scored;
        }
        let regulation = REGULATION_SHOOTOUT_KICKS;
        if self.home_taken <= regulation && self.away_taken <= regulation {
            let home_best = self.home_scored + (regulation - self.home_taken);
            let away_best = self.away_scored + (regulation - self.away_taken);
            if home_best < self.away_scored || away_best < self.home_scored {
                return true;
            }
        }
        // Past the regulation kicks without the sudden-death flag (it is raised after a level last
        // regulation round), the same rule as sudden death applies.
        self.home_taken >= regulation && level_on_kicks && self.home_scored != self.away_scored
    }
}

#[cfg(test)]
mod tests {
    use super::{LiveMatchState, PenaltyShootoutState, Side};
    use crate::live_match::MatchCommand;
    use crate::test_support::{full_side, side_with_two_penalty_takers};
    use crate::types::MatchConfig;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given two equally good shooters, one stronger in composure and the other in decisions,
    /// When each takes the same penalties against the same keeper during play,
    /// Then the calmer striker scores more often.
    #[test]
    fn the_calmer_striker_scores_more_penalties_when_shooting_is_equal() {
        let goals = |taker: &str| {
            let mut state = LiveMatchState::new(
                side_with_two_penalty_takers(),
                full_side("a"),
                MatchConfig::default(),
                vec![],
                vec![],
                false,
            );
            state
                .apply_command(MatchCommand::SetPenaltyTaker {
                    side: Side::Home,
                    player_id: taker.into(),
                })
                .unwrap();
            let mut rng = StdRng::seed_from_u64(1894);
            for minute in 1..=120 {
                let kick = state.resolve_in_match_penalty(minute, Side::Home, &mut rng);
                assert_eq!(kick[0].player_id.as_deref(), Some(taker));
            }
            state.home_score
        };

        let (calmer, other) = (goals("h_fwd0"), goals("h_fwd1"));
        assert!(calmer > other, "{calmer} goals against {other}");
    }

    fn state(
        home_taken: u8,
        away_taken: u8,
        home_scored: u8,
        away_scored: u8,
    ) -> PenaltyShootoutState {
        PenaltyShootoutState {
            round: 0,
            home_taken,
            away_taken,
            home_scored,
            away_scored,
            sudden_death: false,
            ..PenaltyShootoutState::default()
        }
    }

    fn sudden_death(
        home_taken: u8,
        away_taken: u8,
        home_scored: u8,
        away_scored: u8,
    ) -> PenaltyShootoutState {
        PenaltyShootoutState {
            sudden_death: true,
            ..state(home_taken, away_taken, home_scored, away_scored)
        }
    }

    // Regression: 4-4 after five rounds each, home converts its 6th kick.
    // The shootout must NOT be decided before away's reply — regardless of
    // whether the sudden-death flag has been raised.
    #[test]
    fn round_six_not_decided_before_away_replies() {
        assert!(!state(6, 5, 5, 4).decided());
        assert!(!sudden_death(6, 5, 5, 4).decided());
    }

    #[test]
    fn sudden_death_decided_after_completed_pair() {
        assert!(sudden_death(6, 6, 5, 4).decided());
        assert!(sudden_death(7, 7, 5, 6).decided());
    }

    #[test]
    fn sudden_death_continues_while_level() {
        assert!(!sudden_death(6, 6, 5, 5).decided());
    }

    #[test]
    fn regulation_decided_after_five_rounds_with_lead() {
        assert!(state(5, 5, 4, 2).decided());
        assert!(state(5, 5, 2, 4).decided());
    }

    #[test]
    fn regulation_early_decision_when_uncatchable() {
        // 1-4 after four rounds each: home's single remaining kick can't catch up.
        assert!(state(4, 4, 1, 4).decided());
        assert!(state(4, 4, 4, 1).decided());
    }

    #[test]
    fn regulation_level_after_five_rounds_not_decided() {
        assert!(!state(5, 5, 3, 3).decided());
    }

    /// Given home 4 from 4 and away 1 from 3, after home's 4th kick,
    /// When the shootout is checked,
    /// Then it is over: away's two remaining kicks, both scored, would still leave it behind,
    /// so it does not take them.
    #[test]
    fn a_shootout_ends_mid_round_when_the_side_still_to_kick_cannot_catch_up() {
        assert!(state(4, 3, 4, 1).decided());
    }

    /// Given home 3 from 4 and away 1 from 3, after home's 4th kick,
    /// When the shootout is checked,
    /// Then it goes on: away scoring both its remaining kicks would draw level at 3.
    #[test]
    fn a_shootout_goes_on_while_the_side_still_to_kick_can_draw_level() {
        assert!(!state(4, 3, 3, 1).decided());
    }

    /// Given home 0 from 3 and away 2 from 3, after away's 3rd kick,
    /// When the shootout is checked,
    /// Then it goes on: home scoring its two remaining kicks would draw level at 2.
    #[test]
    fn a_shootout_goes_on_while_the_side_behind_can_draw_level_with_two_kicks_left() {
        assert!(!state(3, 3, 0, 2).decided());
    }

    /// Given home 1 from 4 and away 3 from 3, after home's 4th kick,
    /// When the shootout is checked,
    /// Then it is over: home's one remaining kick cannot catch away even before away kicks.
    #[test]
    fn a_shootout_ends_mid_round_when_the_side_that_just_kicked_cannot_catch_up() {
        assert!(state(4, 3, 1, 3).decided());
    }

    /// Given home 5 from 5 and away 3 from 4, after home's 5th kick,
    /// When the shootout is checked,
    /// Then it is over: away's last regulation kick cannot draw it level.
    #[test]
    fn a_shootout_ends_after_homes_fifth_kick_when_away_cannot_draw_level() {
        assert!(state(5, 4, 5, 3).decided());
    }
}

#[cfg(test)]
mod stand_in_tests {
    use super::*;
    use crate::live_match::MatchCommand;
    use crate::test_support::full_side;
    use crate::types::MatchConfig;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    fn put_in_goal(state: &mut LiveMatchState, player_id: &str) {
        state
            .apply_command(MatchCommand::PutInGoal {
                side: Side::Away,
                player_id: player_id.into(),
            })
            .unwrap();
    }

    /// An away side whose keeper, or the defender who goes in goal for him once he is sent off, is
    /// its only player worth anything in goal.
    fn penalty_match(keeper_off: bool) -> LiveMatchState {
        let mut away = full_side("a");
        for player in &mut away.players {
            if player.id == "a_def0" || (!keeper_off && player.id == "a_gk") {
                continue;
            }
            player.positioning = 1;
            player.decisions = 1;
            player.handling = 1;
            player.reflexes = 1;
        }
        let mut state = LiveMatchState::new(
            full_side("h"),
            away,
            MatchConfig::default(),
            vec![],
            vec![],
            true,
        );
        if keeper_off {
            state.test_send_off("a_gk");
            put_in_goal(&mut state, "a_def0");
        }
        state
    }

    /// Given a dismissed keeper and one defender as good as him in goal,
    /// when the home side takes penalties, then it faces that defender every time.
    #[test]
    fn the_stand_in_faces_every_live_penalty() {
        let mut regular = penalty_match(false);
        let mut short = penalty_match(true);
        let mut rng = StdRng::seed_from_u64(1773);
        let mut control = StdRng::seed_from_u64(1773);
        for minute in 1..=90 {
            let expected = regular.resolve_in_match_penalty(minute, Side::Home, &mut control);
            let actual = short.resolve_in_match_penalty(minute, Side::Home, &mut rng);
            assert_eq!(
                actual[0].event_type, expected[0].event_type,
                "kick {minute}"
            );
        }
        assert!((1..90).contains(&regular.home_score));
    }

    /// Given a dismissed keeper and one defender with his handling and reflexes,
    /// when a shootout starts, then that defender faces each home kick.
    #[test]
    fn the_stand_in_faces_every_home_shootout_kick() {
        let mut rng = StdRng::seed_from_u64(1773);
        let mut control = StdRng::seed_from_u64(1773);
        let mut misses = 0;
        for _ in 0..32 {
            let mut regular = penalty_match(false);
            let mut short = penalty_match(true);
            for state in [&mut regular, &mut short] {
                state.phase = MatchPhase::PenaltyShootout;
                state.begin_penalty_shootout();
            }
            // Both sides must take at least three kicks, even in a one-sided shootout.
            for _ in 0..3 {
                let expected = regular.play_penalty_round(&mut control);
                let actual = short.play_penalty_round(&mut rng);
                assert_eq!(actual.events[0].event_type, expected.events[0].event_type);
                if actual.events[0].event_type == EventType::ShootoutMiss {
                    misses += 1;
                }
                regular.play_penalty_round(&mut control);
                short.play_penalty_round(&mut rng);
            }
        }
        assert!((1..96).contains(&misses));
    }

    /// Given the only forward is standing in goal, when the live match picks a penalty taker,
    /// then a midfielder takes the kick.
    #[test]
    fn a_lone_forward_in_goal_leaves_live_penalties_to_midfielders() {
        let mut state = penalty_match(false);
        state.away.players[1].position = Position::Forward;
        state.test_send_off("a_gk");
        put_in_goal(&mut state, "a_def0");
        state.test_send_off("a_fwd0");
        state.test_send_off("a_fwd1");
        let mut rng = StdRng::seed_from_u64(1773);
        for minute in 1..=20 {
            let kicks = state.resolve_in_match_penalty(minute, Side::Away, &mut rng);
            assert!(kicks[0].player_id.as_deref().unwrap().starts_with("a_mid"));
        }
    }
}
