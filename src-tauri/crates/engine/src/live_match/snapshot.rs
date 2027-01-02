use std::collections::HashMap;

use super::{LiveMatchState, MatchPhase, MatchSnapshot, PenaltyShootoutSnapshot};
use crate::report::TeamStats;
use crate::types::{PlayerRole, Side};

// ---------------------------------------------------------------------------
// Snapshot generation — read-only view of match state for the UI
// ---------------------------------------------------------------------------

#[cfg(test)]
thread_local! {
    /// How many snapshots this thread has built.
    ///
    /// A snapshot is the *UI's* view: both teams cloned, both benches cloned,
    /// every set-piece taker and the whole accumulated event log. The AI manager
    /// used to build three of them per minute per side to read about eight
    /// scalars, which is what `observation.rs` exists to stop. This counter is
    /// what keeps it stopped — `observation.rs`'s tests assert that a decision
    /// builds none.
    ///
    /// Thread-local rather than a global atomic, so a test counting on one
    /// thread cannot be disturbed by `cargo test` running its siblings on the
    /// others. The whole thing compiles out of any build that is not a test.
    pub(crate) static SNAPSHOTS_BUILT: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

impl LiveMatchState {
    /// Get a full snapshot of the current match state for the UI.
    pub fn snapshot(&self) -> MatchSnapshot {
        #[cfg(test)]
        SNAPSHOTS_BUILT.with(|built| built.set(built.get() + 1));

        let total_poss = self.home_possession_ticks + self.away_possession_ticks;
        let home_pct = if total_poss > 0 {
            self.home_possession_ticks as f64 / total_poss as f64 * 100.0
        } else {
            50.0
        };

        // Separate yellows by side. A player substituted off sits on his own bench, so a side is
        // its whole squad: reading the eleven alone gave his card to the other side the moment he
        // left the pitch.
        let belongs_to = |side: Side, pid: &str| self.squad(side).any(|p| p.id == pid);
        let mut home_yellows = HashMap::new();
        let mut away_yellows = HashMap::new();
        for (pid, count) in &self.yellows {
            if belongs_to(Side::Home, pid) {
                home_yellows.insert(pid.clone(), *count);
            } else if belongs_to(Side::Away, pid) {
                away_yellows.insert(pid.clone(), *count);
            }
        }

        // Clone teams and patch in live condition values from player_conditions map. The benches
        // too: a player substituted off sits on his side's bench and keeps the condition he left
        // the pitch with, while a substitute who has not played has no entry and keeps his own.
        let mut home_team = self.home.clone();
        let mut away_team = self.away.clone();
        let mut home_bench = self.home_bench.clone();
        let mut away_bench = self.away_bench.clone();
        for p in home_team
            .players
            .iter_mut()
            .chain(away_team.players.iter_mut())
            .chain(home_bench.iter_mut())
            .chain(away_bench.iter_mut())
        {
            if let Some(&cond) = self.player_conditions.get(&p.id) {
                p.condition = cond.round() as u8;
            }
        }

        let mut home_stats = TeamStats::tally(&self.events, Side::Home);
        let mut away_stats = TeamStats::tally(&self.events, Side::Away);
        home_stats.possession_ticks = self.home_possession_ticks;
        away_stats.possession_ticks = self.away_possession_ticks;

        let has_shootout_data =
            self.penalty_state.home_taken > 0 || self.penalty_state.away_taken > 0;
        let penalty_shootout = if self.phase == MatchPhase::PenaltyShootout
            || (self.phase == MatchPhase::Finished && has_shootout_data)
        {
            Some(PenaltyShootoutSnapshot {
                home_taken: self.penalty_state.home_taken,
                away_taken: self.penalty_state.away_taken,
                home_scored: self.penalty_state.home_scored,
                away_scored: self.penalty_state.away_scored,
                sudden_death: self.penalty_state.sudden_death,
                home_order: None,
                away_order: None,
            })
        } else {
            None
        };

        let player_ratings = if self.phase == MatchPhase::Finished {
            self.report_from(self.events.clone())
                .player_stats
                .into_iter()
                .filter(|(_, stats)| stats.rating > 0.0)
                .map(|(id, stats)| (id, stats.rating))
                .collect()
        } else {
            HashMap::new()
        };

        MatchSnapshot {
            phase: self.phase,
            current_minute: self.current_minute,
            home_score: self.home_score,
            away_score: self.away_score,
            possession: self.possession,
            ball_zone: self.ball_zone,
            home_team,
            away_team,
            home_bench,
            away_bench,
            home_possession_pct: home_pct,
            away_possession_pct: 100.0 - home_pct,
            events: self.events.clone(),
            home_subs_made: self.home_subs_made,
            away_subs_made: self.away_subs_made,
            max_subs: self.max_subs,
            home_set_pieces: self.home_set_pieces.clone(),
            away_set_pieces: self.away_set_pieces.clone(),
            substitutions: self.substitutions.clone(),
            allows_extra_time: self.allows_extra_time,
            home_yellows,
            away_yellows,
            sent_off: self
                .off_the_pitch
                .iter()
                .filter(|id| self.was_sent_off(id))
                .cloned()
                .collect(),
            injured_off: self.injured_off.keys().cloned().collect(),
            penalty_shootout,
            player_ratings,
            home_stats,
            away_stats,
            home_admitted_roles: self.admitted_roles(Side::Home),
            away_admitted_roles: self.admitted_roles(Side::Away),
            home_slot_positions: HashMap::new(),
            away_slot_positions: HashMap::new(),
            home_needs_keeper: self.needs_a_keeper(Side::Home),
            away_needs_keeper: self.needs_a_keeper(Side::Away),
            home_can_come_on: self.can_come_on(Side::Home),
            away_can_come_on: self.can_come_on(Side::Away),
            penalty_to_take: self.penalty_to_take,
        }
    }

    /// The roles each starter of `side` may take in the slot he stands in, by player id, in the
    /// engine's role order: what `slot_admits_role` says, asked of every role.
    fn admitted_roles(&self, side: Side) -> HashMap<String, Vec<PlayerRole>> {
        self.team(side)
            .players
            .iter()
            .enumerate()
            .map(|(index, player)| {
                let admitted = PlayerRole::ALL
                    .into_iter()
                    .filter(|role| self.slot_admits_role(side, index, player.position, *role))
                    .collect();
                (player.id.clone(), admitted)
            })
            .collect()
    }
}

#[cfg(test)]
mod team_stats_tests {
    use crate::event::{EventType, MatchEvent};
    use crate::live_match::LiveMatchState;
    use crate::test_support::full_side;
    use crate::types::{MatchConfig, Side, Zone};

    fn state() -> LiveMatchState {
        LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        )
    }

    fn log(
        state: &mut LiveMatchState,
        minute: u8,
        event_type: EventType,
        side: Side,
        player: &str,
    ) {
        state.events.push(
            MatchEvent::new(minute, event_type, side, Zone::attacking_box(side))
                .with_player(player),
        );
    }

    /// Given a match in which home shot twice (one saved, one blocked) and won a corner, and away
    /// committed a foul and was booked,
    /// When a snapshot is taken,
    /// Then each side's figures are its own.
    #[test]
    fn a_snapshot_carries_each_sides_running_figures() {
        let mut state = state();
        log(&mut state, 10, EventType::ShotSaved, Side::Home, "h_fwd0");
        log(&mut state, 12, EventType::ShotBlocked, Side::Home, "h_fwd1");
        log(&mut state, 15, EventType::Corner, Side::Home, "h_mid0");
        log(&mut state, 20, EventType::Foul, Side::Away, "a_def0");
        log(&mut state, 20, EventType::YellowCard, Side::Away, "a_def0");

        let snapshot = state.snapshot();

        assert_eq!(snapshot.home_stats.shots, 2);
        assert_eq!(snapshot.home_stats.shots_on_target, 1);
        assert_eq!(snapshot.home_stats.corners, 1);
        assert_eq!(snapshot.home_stats.fouls, 0);
        assert_eq!(snapshot.away_stats.fouls, 1);
        assert_eq!(snapshot.away_stats.yellow_cards, 1);
        assert_eq!(snapshot.away_stats.shots, 0);
    }

    /// Given a match with some events,
    /// When a snapshot is taken and then more events happen and another is taken,
    /// Then the second shows the running total, not the first's figures.
    #[test]
    fn the_figures_run_on_as_the_match_goes() {
        let mut state = state();
        log(&mut state, 5, EventType::Foul, Side::Home, "h_def0");
        assert_eq!(state.snapshot().home_stats.fouls, 1);

        log(&mut state, 30, EventType::Foul, Side::Home, "h_def1");
        log(&mut state, 31, EventType::Goal, Side::Home, "h_fwd0");

        let snapshot = state.snapshot();
        assert_eq!(snapshot.home_stats.fouls, 2);
        assert_eq!(snapshot.home_stats.goals, 1);
        assert_eq!(snapshot.home_stats.shots_on_target, 1);
    }

    /// Given a match in which the home side held the ball for 60 ticks and the away side for 40,
    /// When a snapshot is taken,
    /// Then each side's figures carry its own ticks, not the other's: the half-time summary reads
    ///      the possession from them.
    #[test]
    fn a_snapshot_carries_each_sides_own_possession_ticks() {
        let mut state = state();
        state.home_possession_ticks = 60;
        state.away_possession_ticks = 40;

        let snapshot = state.snapshot();

        assert_eq!(
            (
                snapshot.home_stats.possession_ticks,
                snapshot.away_stats.possession_ticks
            ),
            (60, 40)
        );
    }

    /// Given a match with a mixed log,
    /// When the snapshot's figures are compared with the report built from the same events,
    /// Then they are equal: the live figures and the post-match ones are one rule.
    #[test]
    fn the_live_figures_are_the_reports_figures() {
        let mut state = state();
        for (minute, kind, side, who) in [
            (3, EventType::PassCompleted, Side::Home, "h_mid0"),
            (4, EventType::PassIntercepted, Side::Away, "a_mid0"),
            (8, EventType::Tackle, Side::Away, "a_def0"),
            (9, EventType::ShotOffTarget, Side::Home, "h_fwd0"),
            (11, EventType::PenaltyAwarded, Side::Away, "a_fwd0"),
            (12, EventType::PenaltyGoal, Side::Away, "a_fwd0"),
            (30, EventType::SecondYellow, Side::Home, "h_def0"),
        ] {
            log(&mut state, minute, kind, side, who);
        }

        let snapshot = state.snapshot();
        let report = state.report_from(state.events.clone());

        assert_eq!(snapshot.home_stats, report.home_stats);
        assert_eq!(snapshot.away_stats, report.away_stats);
        assert_eq!(snapshot.away_stats.penalties, 1);
    }
}

#[cfg(test)]
mod admitted_roles_tests {
    use crate::live_match::LiveMatchState;
    use crate::test_support::full_side;
    use crate::types::{MatchConfig, PlayerRole, Side};

    fn state() -> LiveMatchState {
        LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        )
    }

    /// Given the host has said which roles each slot admits (the left-back's slot Standard and
    /// Stopper, every other Standard only),
    /// When a snapshot is taken,
    /// Then each starter is listed with the roles of his own slot, by id, not those of his line.
    #[test]
    fn a_snapshot_lists_each_starters_slot_roles() {
        let mut state = state();
        let mut slots = vec![vec![PlayerRole::Standard]; 11];
        slots[1] = vec![PlayerRole::Standard, PlayerRole::Stopper];
        state.set_slot_roles(Side::Home, slots);

        let snapshot = state.snapshot();

        assert_eq!(
            snapshot.home_admitted_roles["h_def0"],
            vec![PlayerRole::Standard, PlayerRole::Stopper]
        );
        assert_eq!(
            snapshot.home_admitted_roles["h_def1"],
            vec![PlayerRole::Standard]
        );
        assert_eq!(snapshot.home_admitted_roles.len(), 11);
    }

    /// Given the same slot roles,
    /// When the snapshot is serialized as the screen receives it,
    /// Then the roles are an object by player id of role names, in the field names the screen reads.
    #[test]
    fn the_admitted_roles_reach_the_screen_by_player_id() {
        let mut state = state();
        let mut slots = vec![vec![PlayerRole::Standard]; 11];
        slots[1] = vec![PlayerRole::Standard, PlayerRole::Stopper];
        state.set_slot_roles(Side::Home, slots);

        let sent = serde_json::to_value(state.snapshot()).expect("a snapshot serializes");

        assert_eq!(
            sent["home_admitted_roles"]["h_def0"],
            serde_json::json!(["Standard", "Stopper"])
        );
        assert!(sent["away_admitted_roles"].is_object());
    }

    /// Given no slot roles from the host,
    /// When a snapshot is taken,
    /// Then a defender is offered the roles that suit a defender and not a forward's.
    #[test]
    fn without_slot_roles_a_starter_is_offered_what_suits_his_line() {
        let snapshot = state().snapshot();

        let defender = &snapshot.away_admitted_roles["a_def0"];

        assert!(defender.contains(&PlayerRole::Stopper));
        assert!(!defender.contains(&PlayerRole::Poacher));
    }
}
