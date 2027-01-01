//! Who shoots and who scores: outside penalties a shot can come from every outfield line, and a
//! lone striker is not the only player who shoots. `SHOT_WEIGHT_*` in `shared.rs` gives the source
//! of the shares.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use engine::live_match::LiveMatchState;
use engine::report::GoalSource;
use engine::{EventType, MatchConfig, MatchReport, Position, Side, TeamData, simulate_with_rng};
use rand::SeedableRng;
use rand::rngs::StdRng;

mod common;
mod play;
use common::equal_side;
use play::play_minute;

const SEEDS: u64 = 2000;

/// An equal side in a shape given as defenders and midfielders; the rest are forwards.
fn side_in(formation: &str, defenders: usize, midfielders: usize) -> TeamData {
    let mut side = equal_side("h");
    side.formation = formation.to_string();
    for (index, player) in side.players.iter_mut().enumerate().skip(1) {
        player.position = if index <= defenders {
            Position::Defender
        } else if index <= defenders + midfielders {
            Position::Midfielder
        } else {
            Position::Forward
        };
    }
    side
}

/// A home goal, penalties aside, and who of the side had been sent off by then.
struct HomeGoal {
    scorer: String,
    assister: Option<String>,
    source: GoalSource,
    sent_off: HashSet<String>,
}

/// What a home side did over every seed, penalties aside.
struct Sample {
    side: TeamData,
    /// Each player's shots, whatever came of them.
    shots: HashMap<String, u32>,
    goals: Vec<HomeGoal>,
}

impl Sample {
    fn of(side: TeamData, play: impl Fn(&TeamData, u64) -> MatchReport) -> Self {
        let (mut shots, mut goals) = (HashMap::new(), Vec::new());
        for seed in 0..SEEDS {
            let report = play(&side, seed);
            let mut sent_off = HashSet::new();
            let mut details = report
                .goals
                .iter()
                .filter(|goal| goal.side == Side::Home && goal.goal_source != GoalSource::Penalty);
            for event in report.events.iter().filter(|e| e.side == Side::Home) {
                let player = event.player_id.clone().unwrap_or_default();
                match event.event_type {
                    EventType::RedCard | EventType::SecondYellow => {
                        sent_off.insert(player);
                    }
                    EventType::Goal => {
                        let detail = details.next().expect("the report lists every goal");
                        goals.push(HomeGoal {
                            scorer: detail.scorer_id.clone(),
                            assister: detail.assist_id.clone(),
                            source: detail.goal_source.clone(),
                            sent_off: sent_off.clone(),
                        });
                        *shots.entry(player).or_insert(0) += 1;
                    }
                    EventType::ShotSaved | EventType::ShotBlocked | EventType::ShotOffTarget => {
                        *shots.entry(player).or_insert(0) += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(goals.len() > 1500, "only {} goals to look at", goals.len());
        Self { side, shots, goals }
    }

    fn line_of(&self, id: &str) -> Position {
        let player = self.side.players.iter().find(|player| player.id == id);
        player.expect("he is in the side").position
    }

    /// The share each line has of `goals`.
    fn goal_shares(&self, goals: &[&HomeGoal]) -> HashMap<String, f64> {
        let mut shares = HashMap::new();
        for goal in goals {
            let line = format!("{:?}", self.line_of(&goal.scorer));
            *shares.entry(line).or_insert(0.0) += 1.0 / goals.len() as f64;
        }
        shares
    }

    fn all_goal_shares(&self) -> HashMap<String, f64> {
        self.goal_shares(&self.goals.iter().collect::<Vec<_>>())
    }

    /// The goals each player scored.
    fn goals_by_player(&self) -> HashMap<String, u32> {
        let mut scored = HashMap::new();
        for goal in &self.goals {
            *scored.entry(goal.scorer.clone()).or_insert(0) += 1;
        }
        scored
    }

    /// `counted` for each player of `line`, one who has none included.
    fn in_line(&self, counted: &HashMap<String, u32>, line: Position) -> Vec<u32> {
        let players = self.side.players.iter().filter(|p| p.position == line);
        players
            .map(|player| counted.get(&player.id).copied().unwrap_or(0))
            .collect()
    }
}

fn play_live(home: &TeamData, seed: u64) -> MatchReport {
    let mut state = LiveMatchState::new(
        home.clone(),
        equal_side("a"),
        MatchConfig::default(),
        vec![],
        vec![],
        false,
    );
    let mut rng = StdRng::seed_from_u64(seed);
    while !state.is_finished() {
        play_minute(&mut state, &mut rng);
    }
    state.into_report()
}

fn play_instant(home: &TeamData, seed: u64) -> MatchReport {
    let mut rng = StdRng::seed_from_u64(seed);
    simulate_with_rng(home, &equal_side("a"), &MatchConfig::default(), &mut rng)
}

// Each sample is played once and shared by the tests that read it.

fn live_442() -> &'static Sample {
    static SAMPLE: OnceLock<Sample> = OnceLock::new();
    SAMPLE.get_or_init(|| Sample::of(side_in("4-4-2", 4, 4), play_live))
}

fn instant_442() -> &'static Sample {
    static SAMPLE: OnceLock<Sample> = OnceLock::new();
    SAMPLE.get_or_init(|| Sample::of(side_in("4-4-2", 4, 4), play_instant))
}

fn live_451() -> &'static Sample {
    static SAMPLE: OnceLock<Sample> = OnceLock::new();
    SAMPLE.get_or_init(|| Sample::of(side_in("4-5-1", 4, 5), play_live))
}

fn instant_451() -> &'static Sample {
    static SAMPLE: OnceLock<Sample> = OnceLock::new();
    SAMPLE.get_or_init(|| Sample::of(side_in("4-5-1", 4, 5), play_instant))
}

fn live_433() -> &'static Sample {
    static SAMPLE: OnceLock<Sample> = OnceLock::new();
    SAMPLE.get_or_init(|| Sample::of(side_in("4-3-3", 4, 3), play_live))
}

/// Given a 4-5-1 of equal players,
/// When its shots and goals are counted over many matches,
/// Then its one striker has at least twice as many of both as any other player, and still well
///      under half of the goals.
#[test]
fn a_lone_striker_shoots_and_scores_more_than_anybody_but_not_every_goal() {
    let sample = live_451();
    for counted in [sample.shots.clone(), sample.goals_by_player()] {
        let striker = sample.in_line(&counted, Position::Forward)[0];
        for line in [Position::Defender, Position::Midfielder] {
            for other in sample.in_line(&counted, line) {
                assert!(
                    striker >= 2 * other,
                    "he has {striker}, one {line:?} {other}"
                );
            }
        }
    }
    let share = sample.all_goal_shares()["Forward"];
    assert!((0.33..0.44).contains(&share), "{share:.2} of the goals");
}

/// The equal players of each outfield line shoot about as often as each other.
fn assert_lines_share_their_shots(sample: &Sample) {
    for line in [Position::Defender, Position::Midfielder, Position::Forward] {
        let shots = sample.in_line(&sample.shots, line);
        let (most, fewest) = (shots.iter().max(), shots.iter().min());
        let (most, fewest) = (*most.expect("a player"), *fewest.expect("a player"));
        assert!(
            fewest > 0 && f64::from(most) < 1.25 * f64::from(fewest),
            "{} {line:?}: {shots:?}",
            sample.side.formation
        );
    }
}

/// Given a 4-5-1 of equal players,
/// When each one's shots are counted over many matches,
/// Then the players of a line have about as many each.
#[test]
fn equal_players_of_a_line_share_its_shots_behind_a_lone_striker() {
    assert_lines_share_their_shots(live_451());
}

/// Given a 4-3-3 of equal players,
/// When each one's shots are counted over many matches,
/// Then the three forwards have about as many each, and so do the players of the other lines.
#[test]
fn three_forwards_share_their_shots_evenly() {
    assert_lines_share_their_shots(live_433());
}

/// Given a 4-3-3 of equal players,
/// When its goals are counted over many matches,
/// Then its three forwards score about three in four of them.
#[test]
fn three_forwards_score_most_of_a_sides_goals_but_not_all() {
    let share = live_433().all_goal_shares()["Forward"];
    assert!((0.67..0.79).contains(&share), "{share:.2} of the goals");
}

/// Every outfield line of a 4-4-2 of equals scores its share, and the forwards most.
fn assert_every_line_scores(shares: &HashMap<String, f64>) {
    let share = |line: &str| shares.get(line).copied().unwrap_or(0.0);
    assert!((0.54..0.66).contains(&share("Forward")), "{shares:?}");
    assert!((0.24..0.36).contains(&share("Midfielder")), "{shares:?}");
    assert!((0.07..0.15).contains(&share("Defender")), "{shares:?}");
}

/// Given a 4-4-2 of equal players,
/// When its goals are counted over many matches of the live engine,
/// Then midfielders and defenders score a share of them and the forwards most.
#[test]
fn midfielders_and_defenders_score_too() {
    assert_every_line_scores(&live_442().all_goal_shares());
}

/// Given a 4-4-2 of equal players,
/// When its goals are counted over many matches of the instant engine,
/// Then they are shared out as in the live one.
#[test]
fn midfielders_and_defenders_score_in_the_instant_engine_too() {
    assert_every_line_scores(&instant_442().all_goal_shares());
}

/// The goals that followed `source` are shared among the lines, defenders included.
fn assert_every_line_finishes(sample: &Sample, source: GoalSource) {
    let goals: Vec<_> = sample.goals.iter().filter(|g| g.source == source).collect();
    let shares = sample.goal_shares(&goals);
    for line in ["Defender", "Midfielder", "Forward"] {
        assert!(
            shares.contains_key(line),
            "{} goals: {shares:?}",
            goals.len()
        );
    }
}

/// Given a side that wins corners,
/// When the goals that follow them are counted over many matches of the live engine,
/// Then defenders and midfielders finish some of them, not the forwards alone.
#[test]
fn a_defender_or_a_midfielder_can_finish_a_corner() {
    assert_every_line_finishes(live_442(), GoalSource::Corner);
}

/// Given a side that wins corners,
/// When the goals that follow them are counted over many matches of the instant engine,
/// Then defenders and midfielders finish some of them, not the forwards alone.
#[test]
fn a_defender_or_a_midfielder_can_finish_a_corner_in_the_instant_engine_too() {
    assert_every_line_finishes(instant_442(), GoalSource::Corner);
}

/// Given a side that wins free kicks near the box,
/// When the goals that follow them are counted over many matches of the live engine,
/// Then defenders and midfielders finish some of them, not the forwards alone.
#[test]
fn a_defender_or_a_midfielder_can_finish_a_free_kick() {
    assert_every_line_finishes(live_442(), GoalSource::FreeKick);
}

/// The goalkeeper is on the pitch and takes none of the shots.
fn assert_goalkeeper_never_shoots(sample: &Sample) {
    let shots = sample.in_line(&sample.shots, Position::Goalkeeper);
    assert_eq!(shots, [0]);
}

/// Given a side with outfield players on the pitch,
/// When it shoots in the live engine,
/// Then it is never its goalkeeper.
#[test]
fn a_goalkeeper_does_not_shoot() {
    assert_goalkeeper_never_shoots(live_442());
}

/// Given a side with outfield players on the pitch,
/// When it shoots in the instant engine,
/// Then it is never its goalkeeper.
#[test]
fn a_goalkeeper_does_not_shoot_in_the_instant_engine_either() {
    assert_goalkeeper_never_shoots(instant_442());
}

/// Every goal is set up by a midfielder on the pitch who is not its scorer: five start, so one is
/// there to do it whoever scores.
fn assert_another_midfielder_assists(sample: &Sample) {
    let by_midfielders = sample.all_goal_shares()["Midfielder"];
    assert!(by_midfielders > 0.0, "no midfielder scored");
    for goal in &sample.goals {
        let assister = goal.assister.as_deref().expect("a goal has an assister");
        assert_ne!(assister, goal.scorer, "he set up his own goal");
        assert_eq!(sample.line_of(assister), Position::Midfielder);
        assert!(!goal.sent_off.contains(assister), "he had been sent off");
    }
}

/// Given a side whose midfielders both score and assist,
/// When its goals are looked at over many matches of the live engine,
/// Then each was set up by a midfielder on the pitch other than its scorer.
#[test]
fn another_midfielder_sets_up_each_goal() {
    assert_another_midfielder_assists(live_451());
}

/// Given a side whose midfielders both score and assist,
/// When its goals are looked at over many matches of the instant engine,
/// Then each was set up by a midfielder on the pitch other than its scorer.
#[test]
fn another_midfielder_sets_up_each_goal_in_the_instant_engine_too() {
    assert_another_midfielder_assists(instant_451());
}
