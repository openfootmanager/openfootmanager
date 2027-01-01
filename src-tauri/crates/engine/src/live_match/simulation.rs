use rand::{Rng, RngExt};

use crate::event::{EventType, MatchEvent};
use crate::shared::{
    tactics_break_distance, tactics_break_speed_counter, tactics_counter_press_exposure,
    tactics_counter_press_rewin, tactics_defensive_line_recovery, tactics_pressing_contest,
    tactics_tempo_retention,
};
use crate::types::{Side, Zone};

use super::{LiveMatchState, MatchPhase, MinuteResult};

// ---------------------------------------------------------------------------
// Phase transitions
// ---------------------------------------------------------------------------

impl LiveMatchState {
    /// Whether the match goes on from here: not once it is finished, nor at a final whistle that
    /// has decided it.
    pub fn has_more_to_play(&self) -> bool {
        let level = self.home_score == self.away_score;
        match self.phase {
            MatchPhase::Finished => false,
            MatchPhase::FullTime => self.allows_extra_time && level,
            MatchPhase::ExtraTimeEnd => level,
            _ => true,
        }
    }

    pub(super) fn start_match<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        self.phase = MatchPhase::FirstHalf;
        self.current_minute = 0;
        self.period_started_at = 0;
        self.ball_zone = Zone::Midfield;
        self.possession = Side::Home;
        self.first_half_stoppage = rng.random_range(0..=self.config.stoppage_time_max);

        let evt = MatchEvent::new(0, EventType::KickOff, Side::Home, Zone::Midfield);
        self.events.push(evt.clone());

        MinuteResult {
            minute: 0,
            phase: MatchPhase::FirstHalf,
            events: vec![evt],
            home_score: 0,
            away_score: 0,
            possession: Side::Home,
            ball_zone: Zone::Midfield,
            is_finished: false,
            incidents: Vec::new(),
        }
    }

    pub(super) fn start_second_half<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        self.phase = MatchPhase::SecondHalf;
        // The second half's first minute is 46, or the minute after the first
        // half's stoppage ended — the clock runs on and no minute is played twice.
        let start_min = self.period_kicks_off_at(46);
        self.ball_zone = Zone::Midfield;
        self.possession = Side::Away;
        self.second_half_stoppage = rng.random_range(0..=self.config.stoppage_time_max);

        let evt = MatchEvent::new(
            start_min,
            EventType::SecondHalfStart,
            Side::Away,
            Zone::Midfield,
        );
        self.events.push(evt.clone());

        MinuteResult {
            minute: start_min,
            phase: MatchPhase::SecondHalf,
            events: vec![evt],
            home_score: self.home_score,
            away_score: self.away_score,
            possession: Side::Away,
            ball_zone: Zone::Midfield,
            is_finished: false,
            incidents: Vec::new(),
        }
    }

    pub(super) fn start_et_second_half<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        self.phase = MatchPhase::ExtraTimeSecondHalf;
        let start_min = self.period_kicks_off_at(106);
        self.ball_zone = Zone::Midfield;
        self.possession = Side::Home;
        self.et_second_half_stoppage = rng.random_range(0..=2); // short stoppage in ET

        let evt = MatchEvent::new(
            start_min,
            EventType::SecondHalfStart,
            Side::Home,
            Zone::Midfield,
        );
        self.events.push(evt.clone());

        MinuteResult {
            minute: start_min,
            phase: MatchPhase::ExtraTimeSecondHalf,
            events: vec![evt],
            home_score: self.home_score,
            away_score: self.away_score,
            possession: Side::Home,
            ball_zone: Zone::Midfield,
            is_finished: false,
            incidents: Vec::new(),
        }
    }

    pub(super) fn handle_full_time<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        if self.has_more_to_play() {
            // Go to extra time. The clock carries on from full time, the same way
            // it does into the second half: starting it again at 91 would replay
            // minutes the second half's stoppage has already used.
            self.phase = MatchPhase::ExtraTimeFirstHalf;
            let start_min = self.period_kicks_off_at(91);
            self.ball_zone = Zone::Midfield;
            self.possession = Side::Home;
            self.et_first_half_stoppage = rng.random_range(0..=2);

            let evt = MatchEvent::new(start_min, EventType::KickOff, Side::Home, Zone::Midfield);
            self.events.push(evt.clone());

            MinuteResult {
                minute: start_min,
                phase: MatchPhase::ExtraTimeFirstHalf,
                events: vec![evt],
                home_score: self.home_score,
                away_score: self.away_score,
                possession: Side::Home,
                ball_zone: Zone::Midfield,
                is_finished: false,
                incidents: Vec::new(),
            }
        } else {
            // Match decided in normal time
            self.phase = MatchPhase::Finished;
            self.make_result(true)
        }
    }

    pub(super) fn handle_et_end<R: Rng>(&mut self, _rng: &mut R) -> MinuteResult {
        if self.has_more_to_play() {
            // Go to penalty shootout
            self.phase = MatchPhase::PenaltyShootout;
            self.begin_penalty_shootout();

            let evt = MatchEvent::new(
                self.current_minute,
                EventType::PenaltyAwarded,
                Side::Home,
                Zone::Midfield,
            );
            self.events.push(evt.clone());

            MinuteResult {
                minute: self.current_minute,
                phase: MatchPhase::PenaltyShootout,
                events: vec![evt],
                home_score: self.home_score,
                away_score: self.away_score,
                possession: self.possession,
                ball_zone: Zone::Midfield,
                is_finished: false,
                incidents: Vec::new(),
            }
        } else {
            self.phase = MatchPhase::Finished;
            self.make_result(true)
        }
    }

    // -----------------------------------------------------------------------
    // Core minute simulation
    // -----------------------------------------------------------------------

    pub(super) fn play_minute<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        self.current_minute += 1;
        let minute = self.current_minute;

        // Track possession
        match self.possession {
            Side::Home => self.home_possession_ticks += 1,
            Side::Away => self.away_possession_ticks += 1,
        }

        for side in [Side::Home, Side::Away] {
            if let Some(id) = self.keeper_on_the_pitch(side).map(|p| p.id.clone()) {
                *self.minutes_in_goal.entry(id).or_default() += 1;
            }
        }

        // Deplete stamina for all on-pitch players
        self.deplete_stamina_tick();

        let mut minute_events = match self.penalty_to_take.take() {
            Some(att_side) => self.take_penalty(minute, att_side, rng),
            None => self.play_actions(minute, rng),
        };

        // The ball stays with the side that is to take the penalty.
        if self.penalty_to_take.is_none() {
            self.contest_possession(rng);
        }

        // Record ball zone for AI zone-pressure tracking (cap at 10)
        if self.recent_zones.len() >= 10 {
            self.recent_zones.pop_front();
        }
        self.recent_zones.push_back(self.ball_zone);

        // Check for phase transitions
        let transition_events = self.check_phase_end(minute, rng);
        minute_events.extend(transition_events);

        MinuteResult {
            minute,
            phase: self.phase,
            events: minute_events,
            home_score: self.home_score,
            away_score: self.away_score,
            possession: self.possession,
            ball_zone: self.ball_zone,
            is_finished: self.phase == MatchPhase::Finished,
            incidents: Vec::new(),
        }
    }

    /// The one to three actions of a minute of open play.
    fn play_actions<R: Rng>(&mut self, minute: u8, rng: &mut R) -> Vec<MatchEvent> {
        let mut events = Vec::new();
        let actions = rng.random_range(1..=3u8);
        for _ in 0..actions {
            // A goalkeeper sent off stops play until somebody is in goal, and a side left too
            // short stops it for good.
            if !self.both_goals_are_kept() || self.a_side_is_short() {
                break;
            }
            let new_events = self.resolve_action(minute, rng);
            events.extend(new_events);
        }
        events
    }

    /// Which side has the ball at the end of a minute, and where. Tempo (retention) and pressing
    /// (ball-winning) weight the battle here; neutral dials are ×1.0 and the transition rolls only
    /// fire for non-neutral dials, so a default-vs-default match is byte-identical to the pre-dial
    /// engine.
    fn contest_possession<R: Rng>(&mut self, rng: &mut R) {
        let poss_side = self.possession;
        let def_side = poss_side.opposite();
        let poss_tactics = self.team_ref(poss_side).tactics.clone();
        let def_tactics = self.team_ref(def_side).tactics.clone();
        let mid_att = self.effective_midfield(poss_side) * tactics_tempo_retention(&poss_tactics);
        let mid_def = self.effective_midfield(def_side)
            * tactics_pressing_contest(&def_tactics)
            * tactics_defensive_line_recovery(&def_tactics);
        let retain = mid_att / (mid_att + mid_def);
        if rng.random_range(0.0..1.0f64) > retain {
            // Counter-press: the side losing the ball may win it straight back.
            let rewin = tactics_counter_press_rewin(&poss_tactics);
            if rewin > 0.0 && rng.random_range(0.0..1.0f64) < rewin {
                // Ball retained; possession and zone unchanged.
            } else {
                self.possession = def_side;
                // Break speed: the winner may spring a fast counter forward —
                // and a beaten counter-press leaves the space for one whether
                // the winner intended to break quickly or not.
                let breakaway = tactics_break_speed_counter(&def_tactics)
                    * tactics_break_distance(&def_tactics)
                    + tactics_counter_press_exposure(&poss_tactics);
                if breakaway > 0.0 && rng.random_range(0.0..1.0f64) < breakaway {
                    self.ball_zone = Zone::attacking_third(def_side);
                } else {
                    self.ball_zone = Zone::Midfield;
                }
            }
        }
    }

    /// Set the clock for a period that kicks off at `earliest` or, after
    /// stoppage, at the minute after the last one played, and return that
    /// first minute. The clock is left on the minute before it, as the match
    /// starts on minute 0, so the next minute simulated is the period's first
    /// and `check_phase_end` counts every period the same way.
    fn period_kicks_off_at(&mut self, earliest: u8) -> u8 {
        let first_minute = (self.current_minute + 1).max(earliest);
        self.current_minute = first_minute - 1;
        self.period_started_at = first_minute - 1;
        first_minute
    }

    /// End the period once it has run its full length plus its own stoppage:
    /// 45 simulated minutes a half, 15 an extra-time half, counted from the
    /// minute before it kicked off. A second half kicking off at 49 after a
    /// long first-half stoppage still gets its 45 minutes, 49 to 93. Time is extended for a penalty
    /// still to be taken (Law 10), so the minute of that kick is then the period's last.
    fn check_phase_end<R: Rng>(&mut self, minute: u8, _rng: &mut R) -> Vec<MatchEvent> {
        let mut events = Vec::new();
        if self.penalty_to_take.is_some() {
            return events;
        }
        let played = minute.saturating_sub(self.period_started_at);
        match self.phase {
            MatchPhase::FirstHalf if played >= 45 + self.first_half_stoppage => {
                self.phase = MatchPhase::HalfTime;
                let evt = MatchEvent::new(minute, EventType::HalfTime, Side::Home, Zone::Midfield);
                self.events.push(evt.clone());
                events.push(evt);
            }
            MatchPhase::SecondHalf if played >= 45 + self.second_half_stoppage => {
                self.phase = MatchPhase::FullTime;
                let evt = MatchEvent::new(minute, EventType::FullTime, Side::Home, Zone::Midfield);
                self.events.push(evt.clone());
                events.push(evt);
            }
            MatchPhase::ExtraTimeFirstHalf if played >= 15 + self.et_first_half_stoppage => {
                self.phase = MatchPhase::ExtraTimeHalfTime;
                let evt = MatchEvent::new(minute, EventType::HalfTime, Side::Home, Zone::Midfield);
                self.events.push(evt.clone());
                events.push(evt);
            }
            MatchPhase::ExtraTimeSecondHalf if played >= 15 + self.et_second_half_stoppage => {
                self.phase = MatchPhase::ExtraTimeEnd;
                let evt = MatchEvent::new(minute, EventType::FullTime, Side::Home, Zone::Midfield);
                self.events.push(evt.clone());
                events.push(evt);
            }
            _ => {}
        }
        events
    }

    pub(super) fn make_result(&self, _is_finished: bool) -> MinuteResult {
        MinuteResult {
            minute: self.current_minute,
            phase: self.phase,
            events: Vec::new(),
            home_score: self.home_score,
            away_score: self.away_score,
            possession: self.possession,
            ball_zone: self.ball_zone,
            is_finished: true,
            incidents: Vec::new(),
        }
    }
}
