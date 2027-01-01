//! Leaving the pitch other than by a substitution: sent off, or carried off injured.
//!
//! Either way the side plays on a player short, and `is_on_the_pitch` is the one test of it. What
//! differs is what comes next: an injured player may be replaced, one sent off may not.

use super::LiveMatchState;
use crate::types::Side;

impl LiveMatchState {
    /// Take `player_id` off the pitch injured. The engine reports that a player is hurt; how
    /// badly, and so whether he can go on, is for the host to say, which is why this is not a
    /// `MatchCommand` a manager could send. Whether he went off: one already off the pitch (sent
    /// off later in the minute he was hurt) stays as he was.
    pub fn take_off_injured(&mut self, side: Side, player_id: &str) -> bool {
        if !self.is_on_the_pitch(side, player_id) {
            return false;
        }
        self.off_the_pitch.insert(player_id.to_string());
        self.injured_off
            .insert(player_id.to_string(), self.current_minute);
        true
    }

    /// Whether `player_id` has been taken off the pitch injured.
    pub fn went_off_injured(&self, player_id: &str) -> bool {
        self.injured_off.contains_key(player_id)
    }

    pub(super) fn was_sent_off(&self, player_id: &str) -> bool {
        self.off_the_pitch.contains(player_id) && !self.went_off_injured(player_id)
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use crate::event::EventType;
    use crate::live_match::{LiveMatchState, MatchCommand, MatchPhase};
    use crate::test_support::{full_side, keeper_match_config, player};
    use crate::types::{Position, Side};

    /// A match with no fouls, so nobody else is hurt or sent off, played to `minute`.
    fn match_at(minute: u8) -> LiveMatchState {
        let mut state = LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![player("h_sub", Position::Midfielder)],
            vec![],
            false,
        );
        let mut rng = StdRng::seed_from_u64(1843);
        state.step_minute(&mut rng).unwrap();
        while state.minute() < minute {
            state.step_minute(&mut rng).unwrap();
        }
        state
    }

    fn play_out(mut state: LiveMatchState) -> crate::report::MatchReport {
        let mut rng = StdRng::seed_from_u64(1843);
        while !state.is_finished() {
            state.step_minute(&mut rng).unwrap();
        }
        state.into_report()
    }

    fn substitute(off: &str, on: &str) -> MatchCommand {
        MatchCommand::Substitute {
            side: Side::Home,
            player_off_id: off.into(),
            player_on_id: on.into(),
        }
    }

    /// Given a full side with a four-man midfield,
    /// When one midfielder goes off injured,
    /// Then the side plays as it does with him sent off: he is not on the pitch, his place in
    ///      midfield is empty and the side covers the ground a player short.
    #[test]
    fn a_player_off_injured_leaves_the_gap_a_player_sent_off_leaves() {
        let (mut injured, mut dismissed) = (match_at(30), match_at(30));

        assert!(injured.take_off_injured(Side::Home, "h_mid0"));
        dismissed.test_send_off("h_mid0");

        assert!(!injured.is_on_the_pitch(Side::Home, "h_mid0"));
        for state in [&injured, &dismissed] {
            assert!(
                state.effective_midfield(Side::Home)
                    < match_at(30).effective_midfield(Side::Home) * 0.8
            );
            assert!(state.short_handed_cover(Side::Home) < 1.0);
        }
        assert_eq!(
            injured.effective_midfield(Side::Home),
            dismissed.effective_midfield(Side::Home)
        );
    }

    /// Given a midfielder who goes off injured after 30 minutes,
    /// When the rest of the match is played,
    /// Then he does nothing more in it: no event after the 30th minute names him.
    #[test]
    fn a_player_off_injured_takes_no_further_part() {
        let mut state = match_at(30);
        state.take_off_injured(Side::Home, "h_mid0");

        let report = play_out(state);

        assert!(
            report
                .events
                .iter()
                .any(|event| event.minute <= 30 && event.player_id.as_deref() == Some("h_mid0"))
        );
        assert!(
            report
                .events
                .iter()
                .filter(|event| event.minute > 30)
                .all(|event| event.player_id.as_deref() != Some("h_mid0")
                    && event.secondary_player_id.as_deref() != Some("h_mid0"))
        );
    }

    /// Given a midfielder who goes off injured after 30 minutes and is never replaced,
    /// When the report is drawn up,
    /// Then he played 30 minutes, and the teammates who stayed on played them all.
    #[test]
    fn a_player_off_injured_is_credited_with_his_minutes_until_then() {
        let mut state = match_at(30);
        state.take_off_injured(Side::Home, "h_mid0");

        let report = play_out(state);

        assert_eq!(report.player_stats["h_mid0"].minutes_played, 30);
        assert_eq!(
            report.player_stats["h_mid1"].minutes_played,
            report.total_minutes
        );
    }

    /// Given a midfielder who goes off injured after 30 minutes and is replaced only after 50,
    /// When the report is drawn up,
    /// Then he still played 30 minutes, and his substitute the minutes from the change on.
    #[test]
    fn a_late_replacement_does_not_lengthen_the_injured_players_match() {
        let mut state = match_at(30);
        state.take_off_injured(Side::Home, "h_mid0");
        let mut rng = StdRng::seed_from_u64(1843);
        while state.minute() < 50 {
            state.step_minute(&mut rng).unwrap();
        }
        state.apply_command(substitute("h_mid0", "h_sub")).unwrap();

        let report = play_out(state);

        assert_eq!(report.player_stats["h_mid0"].minutes_played, 30);
        assert_eq!(
            report.player_stats["h_sub"].minutes_played,
            report.total_minutes - 50
        );
    }

    /// Given a midfielder who goes off injured after 30 minutes,
    /// When twenty more minutes are played,
    /// Then his condition is what it was when he went off: he is resting.
    #[test]
    fn a_player_off_injured_tires_no_further() {
        let mut state = match_at(30);
        state.config.fatigue_per_minute = 1.0;
        state.take_off_injured(Side::Home, "h_mid0");
        let before = state.player_conditions.clone();
        let mut rng = StdRng::seed_from_u64(1843);
        while state.minute() < 50 {
            state.step_minute(&mut rng).unwrap();
        }

        assert_eq!(state.player_conditions["h_mid0"], before["h_mid0"]);
        assert!(state.player_conditions["h_mid1"] < before["h_mid1"]);
    }

    /// Given a midfielder off injured and another sent off,
    /// When the manager replaces each,
    /// Then the injured one's place is filled in his line, and the other is refused.
    #[test]
    fn an_injured_player_can_be_replaced_and_one_sent_off_cannot() {
        let mut state = match_at(30);
        state.take_off_injured(Side::Home, "h_mid0");
        state.test_send_off("h_mid1");

        assert_eq!(
            state.apply_command(substitute("h_mid1", "h_sub")),
            Err("be.error.liveMatch.cannotSubstituteSentOffPlayer".to_string())
        );
        assert_eq!(state.apply_command(substitute("h_mid0", "h_sub")), Ok(()));
        let on = &state.team(Side::Home).players[5];
        assert_eq!(
            (on.id.as_str(), on.position),
            ("h_sub", Position::Midfielder)
        );
        assert!(state.is_on_the_pitch(Side::Home, "h_sub"));
    }

    /// Given a player hurt and then sent off in the same minute,
    /// When he is to be taken off injured,
    /// Then nothing changes: he was sent off, so he still cannot be replaced, and the snapshot
    ///      lists him as sent off and not as injured.
    #[test]
    fn a_player_already_sent_off_does_not_go_off_injured() {
        let mut state = match_at(30);
        state.test_send_off("h_mid0");

        assert!(!state.take_off_injured(Side::Home, "h_mid0"));

        assert!(state.apply_command(substitute("h_mid0", "h_sub")).is_err());
        let snapshot = state.snapshot();
        assert!(snapshot.sent_off.contains("h_mid0"));
        assert!(snapshot.injured_off.is_empty());
    }

    /// Given a player off injured,
    /// When the snapshot is taken,
    /// Then it lists him as off injured and nobody as sent off.
    #[test]
    fn the_snapshot_tells_a_player_off_injured_from_one_sent_off() {
        let mut state = match_at(30);
        state.take_off_injured(Side::Home, "h_mid0");

        let snapshot = state.snapshot();

        assert!(snapshot.injured_off.contains("h_mid0"));
        assert!(snapshot.sent_off.is_empty());
    }

    /// Given the designated penalty taker off injured,
    /// When his side is given penalties and then a shootout,
    /// Then another player takes each kick, and he is not in the shootout order.
    #[test]
    fn another_player_takes_the_kicks_of_a_taker_off_injured() {
        let mut state = match_at(30);
        state
            .apply_command(MatchCommand::SetPenaltyTaker {
                side: Side::Home,
                player_id: "h_mid0".into(),
            })
            .unwrap();
        state.take_off_injured(Side::Home, "h_mid0");
        let mut rng = StdRng::seed_from_u64(1843);

        for minute in 31..=50 {
            let kicks = state.resolve_in_match_penalty(minute, Side::Home, &mut rng);
            assert!(matches!(
                kicks[0].event_type,
                EventType::PenaltyGoal | EventType::PenaltyMiss
            ));
            assert!(kicks[0].player_id.as_deref().unwrap().starts_with("h_fwd"));
        }
        state.test_set_phase(MatchPhase::PenaltyShootout);
        state.begin_penalty_shootout();
        let order = state.shootout_order(Side::Home).unwrap();
        assert_eq!(order.player_ids.len(), 10);
        assert!(!order.player_ids.contains(&"h_mid0".to_string()));
    }
}
