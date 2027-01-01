//! A match abandoned because a side has too few players left to play on.

use super::{LiveMatchState, MatchPhase, MinuteResult};
use crate::event::{EventType, MatchEvent};
use crate::types::Side;

/// The fewest players a side may have on the pitch: with one fewer the match is not started, or is
/// abandoned if it is being played (Law 3).
pub const MIN_PLAYERS_ON_THE_PITCH: usize = 7;

/// What a side wins by when the other cannot start or finish the match.
const AWARDED_GOALS: u8 = 3;

/// The result of a match that stood at `played`, home goals first, when a side was short of
/// players. The other side wins 3-0, or keeps a lead of more than that. With both short nobody is
/// given the win, and with neither short there is nothing to award: the score is as played.
pub fn awarded_score(played: (u8, u8), home_is_short: bool, away_is_short: bool) -> (u8, u8) {
    let (home, away) = played;
    match (home_is_short, away_is_short) {
        (true, false) if away.saturating_sub(home) <= AWARDED_GOALS => (0, AWARDED_GOALS),
        (false, true) if home.saturating_sub(away) <= AWARDED_GOALS => (AWARDED_GOALS, 0),
        _ => played,
    }
}

impl LiveMatchState {
    /// Ends the match if a side has too few players left to play on, with the score it is awarded.
    /// Asked before every minute, and by the host once it has taken the injured off, so that the
    /// match ends in the minute the side fell short. Draws nothing.
    ///
    /// The rule is about play, so a shootout that has begun goes on. One that has not is never
    /// reached: the side fell short while the ball was in play.
    pub fn abandon_for_a_short_side(&mut self) -> Option<MinuteResult> {
        if matches!(
            self.phase,
            MatchPhase::PreKickOff | MatchPhase::PenaltyShootout | MatchPhase::Finished
        ) {
            return None;
        }
        let home_is_short = self.is_short(Side::Home);
        let away_is_short = self.is_short(Side::Away);
        if !home_is_short && !away_is_short {
            return None;
        }

        let events: Vec<MatchEvent> = [(Side::Home, home_is_short), (Side::Away, away_is_short)]
            .into_iter()
            .filter(|(_, is_short)| *is_short)
            .map(|(side, _)| {
                MatchEvent::new(
                    self.current_minute,
                    EventType::MatchAbandoned,
                    side,
                    self.ball_zone,
                )
            })
            .collect();
        self.events.extend(events.iter().cloned());
        (self.home_score, self.away_score) = awarded_score(
            (self.home_score, self.away_score),
            home_is_short,
            away_is_short,
        );
        self.phase = MatchPhase::Finished;
        self.penalty_to_take = None;
        Some(MinuteResult {
            events,
            ..self.make_result(true)
        })
    }

    /// Whether the match cannot go on: nothing more is played, though it is over only once
    /// `abandon_for_a_short_side` has said so. A match is not started with a side this short, so
    /// while nobody has left the pitch there is nobody to count.
    pub(super) fn a_side_is_short(&self) -> bool {
        !self.off_the_pitch.is_empty() && (self.is_short(Side::Home) || self.is_short(Side::Away))
    }

    fn is_short(&self, side: Side) -> bool {
        let on_the_pitch = self
            .team_ref(side)
            .players
            .iter()
            .filter(|player| self.is_on_the_pitch(side, &player.id))
            .count();
        on_the_pitch < MIN_PLAYERS_ON_THE_PITCH
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::Xoshiro256PlusPlus;

    use super::awarded_score;
    use crate::event::EventType;
    use crate::live_match::{LiveMatchState, MatchPhase, MinuteResult};
    use crate::test_support::{full_side, keeper_match_config};
    use crate::types::Side;

    fn dice() -> Xoshiro256PlusPlus {
        Xoshiro256PlusPlus::seed_from_u64(1843)
    }

    /// A match between two full sides with no fouls, played to the tenth minute.
    fn match_in_play() -> LiveMatchState {
        let mut state = LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![],
            vec![],
            true,
        );
        let mut rng = dice();
        while state.minute() < 10 {
            state.step_minute(&mut rng).unwrap();
        }
        state
    }

    fn match_after_70_minutes(mut rng: Xoshiro256PlusPlus) -> LiveMatchState {
        let mut state = match_in_play();
        while state.minute() < 70 {
            state.step_minute(&mut rng).unwrap();
        }
        state
    }

    /// Sends off `count` of `side`'s outfielders, the forwards first.
    fn send_off(state: &mut LiveMatchState, side: Side, count: usize) {
        let gone: Vec<String> = state
            .team(side)
            .players
            .iter()
            .rev()
            .take(count)
            .map(|player| player.id.clone())
            .collect();
        for player in gone {
            state.test_send_off(&player);
        }
    }

    fn sides_that_fell_short(minute: &MinuteResult) -> Vec<Side> {
        minute
            .events
            .iter()
            .filter(|event| event.event_type == EventType::MatchAbandoned)
            .map(|event| event.side)
            .collect()
    }

    /// Given a match a side cannot finish, at every kind of score,
    /// When the result is awarded,
    /// Then the other side wins 3-0 whatever the score was, unless it leads by more than three,
    ///      which stands.
    #[test]
    fn the_other_side_wins_three_nil_or_by_the_bigger_lead_it_had() {
        for (played, awarded) in [
            ((0, 0), (3, 0)),
            ((2, 0), (3, 0)),
            ((1, 4), (3, 0)),
            ((4, 1), (3, 0)),
            ((4, 0), (4, 0)),
            ((6, 2), (6, 2)),
        ] {
            assert_eq!(awarded_score(played, false, true), awarded, "{played:?}");
            let mirrored = (played.1, played.0);
            let expected = (awarded.1, awarded.0);
            assert_eq!(awarded_score(mirrored, true, false), expected);
        }
    }

    /// Given a match both sides are too short to finish,
    /// When the result is awarded,
    /// Then the score stands: neither side is given a win the other could claim as well.
    #[test]
    fn nobody_is_given_the_win_when_both_sides_are_short() {
        assert_eq!(awarded_score((2, 1), true, true), (2, 1));
        assert_eq!(awarded_score((0, 0), true, true), (0, 0));
    }

    /// Given a side with four sent off, and then a fifth,
    /// When the next minute is to be played each time,
    /// Then with seven left it is played, and with six the match is over there, lost 3-0, without
    ///      a minute or a draw more.
    #[test]
    fn a_match_goes_on_with_seven_and_is_abandoned_with_six() {
        let mut state = match_in_play();
        let mut rng = dice();
        send_off(&mut state, Side::Home, 4);
        let played = state.step_minute(&mut rng).unwrap();
        assert!(!played.is_finished);

        send_off(&mut state, Side::Home, 5);
        let before = rng.clone();
        let abandoned = state.step_minute(&mut rng).unwrap();

        assert!(abandoned.is_finished);
        assert_eq!(abandoned.phase, MatchPhase::Finished);
        assert_eq!(abandoned.minute, played.minute);
        assert_eq!(sides_that_fell_short(&abandoned), [Side::Home]);
        assert_eq!((abandoned.home_score, abandoned.away_score), (0, 3));
        assert_eq!(rng, before);
    }

    /// Given a side with three sent off and two gone off injured,
    /// When it is asked whether the match can go on,
    /// Then it cannot: whoever is not on the pitch counts, however he left it.
    #[test]
    fn the_injured_count_against_a_side_as_the_sent_off_do() {
        let mut state = match_in_play();
        send_off(&mut state, Side::Away, 3);
        state.take_off_injured(Side::Away, "a_def0");
        assert!(state.abandon_for_a_short_side().is_none());

        state.take_off_injured(Side::Away, "a_def1");

        let abandoned = state.abandon_for_a_short_side().expect("six are left");
        assert_eq!(sides_that_fell_short(&abandoned), [Side::Away]);
    }

    /// Given a side without its goalkeeper and with six players left,
    /// When the next minute is to be played,
    /// Then the match is abandoned, not held up for somebody to go in goal.
    #[test]
    fn a_short_side_without_a_goalkeeper_is_not_asked_for_one() {
        let mut state = match_in_play();
        send_off(&mut state, Side::Home, 4);
        state.test_send_off("h_gk");

        let minute = state.step_minute(&mut dice()).expect("the match ends");

        assert!(minute.is_finished);
    }

    /// Given both sides with six left in the same minute, at 1-0,
    /// When the match is abandoned,
    /// Then the feed says it of both and the score stands.
    #[test]
    fn both_sides_short_in_one_minute_end_the_match_at_its_score() {
        let mut state = match_in_play();
        state.test_set_score(1, 0);
        send_off(&mut state, Side::Home, 5);
        send_off(&mut state, Side::Away, 5);

        let abandoned = state.abandon_for_a_short_side().expect("both are short");

        assert_eq!(sides_that_fell_short(&abandoned), [Side::Home, Side::Away]);
        assert_eq!((abandoned.home_score, abandoned.away_score), (1, 0));
    }

    /// Given a level cup tie whose away side falls to six in the last minute of extra time,
    /// When the match moves on,
    /// Then it goes to the home side there: no shootout is begun.
    #[test]
    fn a_side_short_at_the_final_whistle_does_not_reach_the_shootout() {
        let mut state = match_in_play();
        state.test_set_score(1, 1);
        state.test_set_phase(MatchPhase::ExtraTimeEnd);
        send_off(&mut state, Side::Away, 5);

        let abandoned = state.step_minute(&mut dice()).unwrap();

        assert!(abandoned.is_finished);
        assert_eq!((abandoned.home_score, abandoned.away_score), (3, 0));
        assert!(state.snapshot().penalty_shootout.is_none());
    }

    /// Given a shootout that has begun,
    /// When a side is left with six,
    /// Then the shootout is kicked to its end and decides the tie: play was over.
    #[test]
    fn a_shootout_that_has_begun_goes_on_with_six() {
        let mut state = match_in_play();
        state.test_set_score(1, 1);
        state.test_set_phase(MatchPhase::ExtraTimeEnd);
        let mut rng = dice();
        state.step_minute(&mut rng).unwrap();
        send_off(&mut state, Side::Away, 5);

        let last = loop {
            let kick = state.step_minute(&mut rng).unwrap();
            assert!(sides_that_fell_short(&kick).is_empty());
            if kick.is_finished {
                break kick;
            }
        };

        assert_eq!((last.home_score, last.away_score), (1, 1));
        let report = state.into_report();
        assert_ne!(report.home_penalties, report.away_penalties);
    }

    /// Given a side that leads on the pitch and then falls to six,
    /// When the report is drawn up,
    /// Then the result is the awarded one, as on the scoreboard, while the goals, the minutes and
    ///      the side's own figures are those of the match that was played.
    #[test]
    fn the_report_awards_the_result_and_keeps_what_was_played() {
        let mut state = (0..200)
            .map(|seed| match_after_70_minutes(Xoshiro256PlusPlus::seed_from_u64(seed)))
            .find(|state| state.home_score > state.away_score)
            .expect("the home side leads in one of them");
        let scored = state.home_score;
        send_off(&mut state, Side::Home, 5);
        state.abandon_for_a_short_side().expect("six are left");

        let on_the_board = (state.home_score, state.away_score);
        let report = state.into_report();

        assert_eq!((report.home_goals, report.away_goals), on_the_board);
        assert_eq!(report.home_goals, 0);
        assert_eq!(report.home_stats.goals, scored);
        let by_players: u8 = report.player_stats.values().map(|stats| stats.goals).sum();
        assert_eq!(by_players, scored + report.away_stats.goals);
        assert_eq!(report.player_stats["a_mid0"].minutes_played, 70);
        assert_eq!(report.total_minutes, 70);
    }

    /// Given a side that has conceded nothing and falls to six after 70 minutes,
    /// When its goalkeeper's match is recorded,
    /// Then he kept a clean sheet: the three goals awarded were never scored past him.
    #[test]
    fn awarded_goals_are_not_conceded_by_the_goalkeeper() {
        let mut state = match_after_70_minutes(dice());
        state.events.retain(|event| !event.is_goal());
        send_off(&mut state, Side::Home, 5);
        state.abandon_for_a_short_side().expect("six are left");

        let report = state.into_report();

        assert_eq!(report.away_goals, 3);
        assert!(report.player_stats["h_gk"].clean_sheet);
    }
}
