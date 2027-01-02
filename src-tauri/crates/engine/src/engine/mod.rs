mod fouls;
mod resolution;

use rand::{Rng, RngExt};

use crate::event::{EventType, MatchEvent};
use crate::report::MatchReport;
use crate::shared::{self, PlayerSnap};
use crate::types::{MatchConfig, Position, Side, TeamData, Zone};

// ---------------------------------------------------------------------------
// MatchEngine — the core minute-by-minute simulator
// ---------------------------------------------------------------------------

/// Simulate a full match between two teams and return a detailed report.
///
/// The caller supplies the generator, and there is no variant that draws one from the operating
/// system: a match the game plays must replay from the save's seed (#597).
pub fn simulate_with_rng<R: Rng>(
    home: &TeamData,
    away: &TeamData,
    config: &MatchConfig,
    rng: &mut R,
) -> MatchReport {
    // A side with nobody on its books cannot play. Refusing here keeps every
    // player lookup below total: there is always someone to pick.
    if home.players.is_empty() || away.players.is_empty() {
        return MatchReport::from_events(Vec::new(), 0, 0, 0);
    }

    let mut ctx = MatchContext::new(home, away, config);

    // Kick-off
    ctx.emit(MatchEvent::new(
        0,
        EventType::KickOff,
        Side::Home,
        Zone::Midfield,
    ));
    ctx.ball_zone = Zone::Midfield;
    ctx.possession = Side::Home;

    // --- First half (minutes 1–45 + stoppage) ---
    let first_half_stoppage = rng.random_range(0..=config.stoppage_time_max);
    let first_half_end = 45 + first_half_stoppage;
    for minute in 1..=first_half_end {
        simulate_minute(&mut ctx, minute, rng);
    }
    ctx.emit(MatchEvent::new(
        first_half_end,
        EventType::HalfTime,
        Side::Home,
        Zone::Midfield,
    ));

    // Reset ball position for second half
    let second_half_start = first_half_end + 1;
    ctx.ball_zone = Zone::Midfield;
    ctx.possession = Side::Away;
    ctx.emit(MatchEvent::new(
        second_half_start,
        EventType::SecondHalfStart,
        Side::Away,
        Zone::Midfield,
    ));

    // --- Second half (minutes 46–90 + stoppage) ---
    let second_half_stoppage = rng.random_range(0..=config.stoppage_time_max);
    let match_end = 90 + first_half_stoppage + second_half_stoppage;
    for minute in second_half_start..=match_end {
        simulate_minute(&mut ctx, minute, rng);
    }
    let total_minutes = match_end;
    ctx.emit(MatchEvent::new(
        match_end,
        EventType::FullTime,
        Side::Home,
        Zone::Midfield,
    ));

    let tracked_player_ids = home
        .players
        .iter()
        .chain(away.players.iter())
        .map(|player| player.id.clone())
        .collect();

    let mut report = MatchReport::from_events_with_players(
        ctx.events,
        ctx.home_possession_ticks,
        ctx.away_possession_ticks,
        total_minutes,
        tracked_player_ids,
        &std::collections::HashMap::new(),
    );
    for (id, minutes) in ctx.stand_in_minutes {
        if let Some(stats) = report.player_stats.get_mut(id) {
            stats.minutes_in_goal = Some(minutes);
        }
    }
    report.assign_ratings(
        &home.players.iter().collect::<Vec<_>>(),
        &away.players.iter().collect::<Vec<_>>(),
    );
    report
}

// ---------------------------------------------------------------------------
// Internal context carried through the simulation
// ---------------------------------------------------------------------------

pub(crate) struct MatchContext<'a> {
    pub(crate) home: &'a TeamData,
    pub(crate) away: &'a TeamData,
    pub(crate) config: &'a MatchConfig,
    pub(crate) home_score: u8,
    pub(crate) away_score: u8,
    pub(crate) ball_zone: Zone,
    pub(crate) possession: Side,
    pub(crate) events: Vec<MatchEvent>,
    pub(crate) home_possession_ticks: u32,
    pub(crate) away_possession_ticks: u32,
    pub(crate) yellows: std::collections::HashMap<String, u8>,
    pub(crate) sent_off: std::collections::HashSet<String>,
    // A regular keeper already gets his minutes from the report, but an
    // outfielder may have spent only part of the match in goal.
    stand_in_minutes: std::collections::HashMap<&'a str, u8>,
    /// Team-level condition scalar (0.0–1.0). Starts from mean player condition, depletes per minute.
    pub(crate) home_condition: f64,
    pub(crate) away_condition: f64,
}

fn team_avg_condition(team: &TeamData) -> f64 {
    if team.players.is_empty() {
        return 1.0;
    }
    let sum: f64 = team.players.iter().map(|p| p.condition as f64).sum();
    (sum / team.players.len() as f64 / 100.0).clamp(0.5, 1.0)
}

impl<'a> MatchContext<'a> {
    fn new(home: &'a TeamData, away: &'a TeamData, config: &'a MatchConfig) -> Self {
        Self {
            home,
            away,
            config,
            home_score: 0,
            away_score: 0,
            ball_zone: Zone::Midfield,
            possession: Side::Home,
            events: Vec::with_capacity(200),
            home_possession_ticks: 0,
            away_possession_ticks: 0,
            yellows: std::collections::HashMap::new(),
            sent_off: std::collections::HashSet::new(),
            stand_in_minutes: std::collections::HashMap::new(),
            home_condition: team_avg_condition(home),
            away_condition: team_avg_condition(away),
        }
    }

    pub(crate) fn emit(&mut self, event: MatchEvent) {
        self.events.push(event);
    }

    pub(crate) fn team(&self, side: Side) -> &'a TeamData {
        match side {
            Side::Home => self.home,
            Side::Away => self.away,
        }
    }

    pub(crate) fn add_goal(&mut self, side: Side) {
        match side {
            Side::Home => self.home_score += 1,
            Side::Away => self.away_score += 1,
        }
    }
}

/// Pick a random player from a side, preferring a given position, and return
/// a snapshot so we don't hold a borrow on the context.
fn snap_player<R: Rng>(
    ctx: &MatchContext,
    side: Side,
    preferred: Position,
    rng: &mut R,
) -> PlayerSnap {
    let team = ctx.team(side);
    crate::shared::snap_from_squad(&team.players, &ctx.sent_off, preferred, rng)
        .unwrap_or_else(PlayerSnap::nobody)
}

// ---------------------------------------------------------------------------
// Minute simulation
// ---------------------------------------------------------------------------

fn simulate_minute<R: Rng>(ctx: &mut MatchContext, minute: u8, rng: &mut R) {
    for team in [ctx.home, ctx.away] {
        if let Some(keeper) = shared::goalkeeper_in_goal(&team.players, &ctx.sent_off)
            && keeper.position != Position::Goalkeeper
        {
            *ctx.stand_in_minutes.entry(keeper.id.as_str()).or_default() += 1;
        }
    }
    match ctx.possession {
        Side::Home => ctx.home_possession_ticks += 1,
        Side::Away => ctx.away_possession_ticks += 1,
    }

    // Deplete team condition ~0.18 over 90 minutes (floor at 0.70, but never increase
    // if condition is already below 0.70 at match start).
    let depletion = ctx.config.fatigue_per_minute / 100.0;
    ctx.home_condition = (ctx.home_condition - depletion).max(0.70_f64.min(ctx.home_condition));
    ctx.away_condition = (ctx.away_condition - depletion).max(0.70_f64.min(ctx.away_condition));

    let actions = rng.random_range(1..=3u8);
    for _ in 0..actions {
        resolution::resolve_action(ctx, minute, rng);
    }

    // Possession contest via midfield battle. Tempo (retention) and pressing
    // (ball-winning) weight the battle; transition dials act on the flip. Neutral
    // dials are ×1.0 / no-roll, so default sides match the pre-dial engine.
    let poss_side = ctx.possession;
    let def_side = poss_side.opposite();
    let poss_tactics = ctx.team(poss_side).tactics.clone();
    let def_tactics = ctx.team(def_side).tactics.clone();
    let mid_att = resolution::effective_midfield(ctx, poss_side)
        * shared::tactics_tempo_retention(&poss_tactics);
    let mid_def = resolution::effective_midfield(ctx, def_side)
        * shared::tactics_pressing_contest(&def_tactics)
        * shared::tactics_defensive_line_recovery(&def_tactics);
    let retain = mid_att / (mid_att + mid_def);
    if rng.random_range(0.0..1.0f64) > retain {
        let rewin = shared::tactics_counter_press_rewin(&poss_tactics);
        if rewin > 0.0 && rng.random_range(0.0..1.0f64) < rewin {
            // Counter-press wins it straight back; nothing changes.
        } else {
            ctx.possession = def_side;
            // A counter-press that has just been beaten leaves its side out of
            // shape, so the opponent breaks away whatever its own break speed.
            let breakaway = shared::tactics_break_speed_counter(&def_tactics)
                * shared::tactics_break_distance(&def_tactics)
                + shared::tactics_counter_press_exposure(&poss_tactics);
            if breakaway > 0.0 && rng.random_range(0.0..1.0f64) < breakaway {
                ctx.ball_zone = Zone::attacking_third(def_side);
            } else {
                ctx.ball_zone = Zone::Midfield;
            }
        }
    }
}

#[cfg(test)]
mod empty_squad_tests {
    use super::*;
    use crate::types::{MatchConfig, PlayStyle, TacticsConfig, TeamData};
    use rand::SeedableRng;

    /// Either side empty refuses the match before any draw, so any seed shows it.
    fn seeded() -> rand::rngs::StdRng {
        rand::rngs::StdRng::seed_from_u64(241)
    }

    fn one_player(id: &str) -> crate::types::PlayerData {
        crate::types::PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position: crate::types::Position::Forward,
            pace: 60,
            stamina: 60,
            strength: 60,
            agility: 60,
            passing: 60,
            shooting: 60,
            tackling: 60,
            dribbling: 60,
            defending: 60,
            positioning: 60,
            vision: 60,
            decisions: 60,
            composure: 60,
            aggression: 50,
            teamwork: 60,
            leadership: 50,
            handling: 20,
            reflexes: 30,
            aerial: 60,
            condition: 100,
            fitness: 100,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
            ovr: 60,
            traits: vec![],
            role: crate::types::PlayerRole::Standard,
        }
    }

    fn empty_team(id: &str) -> TeamData {
        TeamData {
            id: id.to_string(),
            name: id.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: TacticsConfig::default(),
            players: vec![],
        }
    }

    /// A club with nobody on its books used to take the whole game down: the
    /// player picker indexed `players[0]`, the panic unwound out of the match
    /// engine and through the day loop, and the Tauri command it was running
    /// under never returned a response — so the window simply stopped
    /// responding, with nothing written anywhere to say why.
    ///
    /// A match that cannot be played is a goalless non-event, not a crash.
    #[test]
    fn a_side_with_no_players_does_not_bring_the_game_down() {
        let report = simulate_with_rng(
            &empty_team("home"),
            &empty_team("away"),
            &MatchConfig::default(),
            &mut seeded(),
        );

        assert_eq!(report.home_goals, 0);
        assert_eq!(report.away_goals, 0);
    }

    #[test]
    fn one_empty_side_is_enough_to_refuse_the_match() {
        let mut filled = empty_team("away");
        filled.players.push(one_player("a1"));
        let report = simulate_with_rng(
            &empty_team("home"),
            &filled,
            &MatchConfig::default(),
            &mut seeded(),
        );
        assert_eq!((report.home_goals, report.away_goals), (0, 0));
    }
}

#[cfg(test)]
mod seeded_match_tests {
    use super::*;
    use crate::live_match::LiveMatchState;
    use crate::test_support::{full_side, keeper_match_config, play_minute};
    use rand::SeedableRng;
    use rand::rngs::Xoshiro256PlusPlus;

    /// The pinned values are the match as it is played since #1843, when who fouls in the box became
    /// a draw of its own and the card came before the penalty. They say only that it has not
    /// changed since, so a change to the rules or to the order of the draws is expected to move
    /// them.
    fn assert_original_match(report: MatchReport, mut rng: Xoshiro256PlusPlus, expected_log: u64) {
        // FNV-1a pins all the events, including player ids and live commentary, without
        // checking in two full logs. Seed 2 was chosen for its away penalty.
        let bytes = serde_json::to_vec(&report.events).unwrap();
        let log = bytes
            .into_iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
            });
        // Compared together, so a changed score cannot hide a changed log or next draw.
        assert_eq!(
            (
                (report.home_goals, report.away_goals),
                report.away_stats.penalties,
                report.events.len(),
                rng.next_u64(),
                log,
            ),
            ((4, 5), 1, 253, 2_512_729_875_704_602_000, expected_log),
            "score, away penalties, events, next draw, event log"
        );
    }

    /// Given two starting keepers, when the instant match runs with seed 2,
    /// then the score, events and next draw are the pinned ones.
    #[test]
    fn both_keepers_keep_the_original_seeded_instant_match() {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(2);
        let report = simulate_with_rng(
            &full_side("h"),
            &full_side("a"),
            &keeper_match_config(),
            &mut rng,
        );
        assert_original_match(report, rng, 0xe6cd_1e33_4506_216f);
    }

    /// Given two starting keepers, when the live match runs with seed 2,
    /// then the score, events and next draw are the pinned ones.
    #[test]
    fn both_keepers_keep_the_original_seeded_live_match() {
        let mut state = LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![],
            vec![],
            false,
        );
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(2);
        while !state.is_finished() {
            play_minute(&mut state, &mut rng);
        }
        assert_original_match(state.into_report(), rng, 0x6ec3_5b9c_1166_1052);
    }
}
