//! What the AI manager decides, and when.
//!
//! `live_match_tests.rs` covers the match machinery; this binary is about the
//! manager standing on the touchline. Every test here builds a situation a
//! supporter would recognise — "two down with twenty minutes left and five subs
//! unused" — and asserts the bench gets used.

use ::engine::ai::{
    AiPersonality, AiProfile, MAX_UNDER_PRICED_DIALS, ai_decide, under_priced_dials,
};
use ::engine::*;
use rand::SeedableRng;
use rand::rngs::StdRng;

mod play;
use play::play_minute;

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn player(id: &str, position: Position, skill: u8, condition: u8) -> PlayerData {
    PlayerData {
        id: id.to_string(),
        name: id.to_string(),
        position,
        ovr: skill,
        condition,
        fitness: 80,
        injury_risk: 1.0,
        line_familiarity: [1.0; 4],
        morale_factor: 1.0,
        pace: skill,
        stamina: skill,
        strength: skill,
        agility: skill,
        passing: skill,
        shooting: skill,
        tackling: skill,
        dribbling: skill,
        defending: skill,
        positioning: skill,
        vision: skill,
        decisions: skill,
        composure: skill,
        aggression: skill,
        teamwork: skill,
        leadership: skill,
        handling: skill,
        reflexes: skill,
        aerial: skill,
        traits: vec![],
        role: PlayerRole::Standard,
    }
}

/// A conventional 4-4-2, every player at `skill` and `condition`.
fn eleven(prefix: &str, skill: u8, condition: u8) -> Vec<PlayerData> {
    let mut players = vec![player(
        &format!("{prefix}_gk"),
        Position::Goalkeeper,
        skill,
        condition,
    )];
    for i in 0..4 {
        players.push(player(
            &format!("{prefix}_def{i}"),
            Position::Defender,
            skill,
            condition,
        ));
    }
    for i in 0..4 {
        players.push(player(
            &format!("{prefix}_mid{i}"),
            Position::Midfielder,
            skill,
            condition,
        ));
    }
    for i in 0..2 {
        players.push(player(
            &format!("{prefix}_fwd{i}"),
            Position::Forward,
            skill,
            condition,
        ));
    }
    players
}

fn team(id: &str, players: Vec<PlayerData>) -> TeamData {
    TeamData {
        id: id.to_string(),
        name: id.to_string(),
        formation: "4-4-2".to_string(),
        play_style: PlayStyle::Balanced,
        tactics: TacticsConfig::default(),
        players,
    }
}

/// One of each position, so every replacement search finds cover.
fn bench(prefix: &str, skill: u8) -> Vec<PlayerData> {
    vec![
        player(
            &format!("{prefix}_sub_gk"),
            Position::Goalkeeper,
            skill,
            100,
        ),
        player(&format!("{prefix}_sub_def"), Position::Defender, skill, 100),
        player(
            &format!("{prefix}_sub_mid"),
            Position::Midfielder,
            skill,
            100,
        ),
        player(&format!("{prefix}_sub_fwd"), Position::Forward, skill, 100),
    ]
}

fn profile(experience: u8, personality: AiPersonality) -> AiProfile {
    AiProfile {
        reputation: 500,
        experience,
        personality,
    }
}

/// Every manager the game can produce: the three archetypes at the bottom, the
/// middle and the top of the experience range.
fn every_manager() -> Vec<(String, AiProfile)> {
    let mut all = Vec::new();
    for experience in [20u8, 50, 90] {
        for personality in [
            AiPersonality::Pragmatist,
            AiPersonality::Visionary,
            AiPersonality::Reactive,
        ] {
            all.push((
                format!("{personality:?} on {experience} experience"),
                profile(experience, personality),
            ));
        }
    }
    all
}

/// What the manager did, counted by kind.
#[derive(Default)]
struct Interventions {
    substitutions: usize,
    style_changes: usize,
    formation_changes: usize,
}

impl Interventions {
    fn any(&self) -> bool {
        self.substitutions + self.style_changes + self.formation_changes > 0
    }
}

/// Play out a match in which the home side is `home_goals`–`away_goals` down for
/// as long as it lasts, and report what the home manager did about it.
///
/// The scoreline is re-pinned every minute rather than reached by simulation:
/// the point of these tests is what a manager does in a given position, and a
/// position arrived at by rolling dice makes the test about the seed.
fn a_match_stuck_at(
    home_goals: u8,
    away_goals: u8,
    from_minute: u8,
    profile: &AiProfile,
) -> Interventions {
    let mut state = LiveMatchState::new(
        team("home", eleven("home", 60, 100)),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 55),
        bench("away", 55),
        false,
    );

    let mut rng = StdRng::seed_from_u64(11);
    let mut did = Interventions::default();

    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        if state.minute() < from_minute {
            continue;
        }
        state.test_set_score(home_goals, away_goals);
        for cmd in ai_decide(&state, Side::Home, profile, &mut rng) {
            match cmd {
                MatchCommand::Substitute { .. } => did.substitutions += 1,
                MatchCommand::ChangePlayStyle { .. } => did.style_changes += 1,
                MatchCommand::ChangeFormation { .. } => did.formation_changes += 1,
                _ => {}
            }
            let _ = state.apply_command(cmd);
        }
    }

    did
}

// ---------------------------------------------------------------------------
// A manager who is losing does something about it
// ---------------------------------------------------------------------------

/// The report that started this work: *"AI managers seem to be too dumb. They
/// don't change playstyles that much."*
///
/// Two goals down with twenty minutes left and a full bench is the least
/// ambiguous position in football. Every manager in the game reacts to it —
/// there is nothing here for a personality or a thin CV to disagree about, so
/// the sweep is over every profile the game can build.
#[test]
fn two_goals_down_at_seventy_every_manager_uses_the_bench() {
    for (who, profile) in every_manager() {
        let did = a_match_stuck_at(0, 2, 70, &profile);
        assert!(
            did.any(),
            "{who} watched his side lose 0-2 from the seventieth minute with five \
             substitutions and a full bench available, and did not make one \
             substitution, change of style or change of shape."
        );
    }
}

/// The same position, but stop the clock the moment the second half kicks off.
///
/// Half-time is when managers change matches, and the AI used to sit it out
/// entirely: `ai_decide` returned early on any phase that was not being played,
/// and `HalfTime` is a phase of its own.
fn a_first_half_stuck_at(home_goals: u8, away_goals: u8, profile: &AiProfile) -> Interventions {
    let mut state = LiveMatchState::new(
        team("home", eleven("home", 60, 100)),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 55),
        bench("away", 55),
        false,
    );

    let mut rng = StdRng::seed_from_u64(11);
    let mut did = Interventions::default();

    loop {
        let result = play_minute(&mut state, &mut rng);
        if result.is_finished || state.phase() == MatchPhase::SecondHalf {
            break;
        }
        state.test_set_score(home_goals, away_goals);
        for cmd in ai_decide(&state, Side::Home, profile, &mut rng) {
            match cmd {
                MatchCommand::Substitute { .. } => did.substitutions += 1,
                MatchCommand::ChangePlayStyle { .. } => did.style_changes += 1,
                MatchCommand::ChangeFormation { .. } => did.formation_changes += 1,
                _ => {}
            }
            let _ = state.apply_command(cmd);
        }
    }

    did
}

#[test]
fn two_goals_down_at_half_time_every_manager_uses_the_interval() {
    for (who, profile) in every_manager() {
        let did = a_first_half_stuck_at(0, 2, &profile);
        assert!(
            did.any(),
            "{who} went in two goals down at half time and came back out with the \
             same eleven, the same shape and the same instructions."
        );
    }
}

// ---------------------------------------------------------------------------
// The bench is not a place players come back from
// ---------------------------------------------------------------------------

/// A substituted player is pushed back onto the bench Vec — he has to go
/// somewhere, and the UI lists him — but he cannot come back on, and
/// `do_substitution` rejects it.
///
/// That rejection used to be the only thing standing between the AI and an
/// infinite loop, and it worked by accident: the old per-minute lottery would
/// propose the dead swap, get an `Err` back, and roll again next minute. A
/// manager who decides the same thing every time he looks does not get that
/// second chance — he proposes the same impossible substitution at every
/// checkpoint for the rest of the match, and makes none of the ones he could.
///
/// The trap is worst for exactly the player most likely to be taken off: a tired
/// star outranks every fresh reserve on the bench, so he is the first name the
/// replacement search returns.
#[test]
fn a_player_already_taken_off_is_never_asked_to_come_back_on() {
    let mut starters = eleven("home", 60, 100);
    // Two exhausted midfielders. The first is far the best player in the squad,
    // so once he is on the bench he outranks every reserve there.
    for p in starters.iter_mut() {
        if p.id == "home_mid0" {
            p.condition = 20;
            for attr in [
                &mut p.pace,
                &mut p.stamina,
                &mut p.strength,
                &mut p.passing,
                &mut p.shooting,
                &mut p.tackling,
                &mut p.dribbling,
                &mut p.defending,
                &mut p.positioning,
                &mut p.vision,
                &mut p.decisions,
            ] {
                *attr = 95;
            }
        }
        if p.id == "home_mid1" {
            p.condition = 21;
        }
    }

    let mut state = LiveMatchState::new(
        team("home", starters),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 40),
        bench("away", 40),
        false,
    );

    let mut rng = StdRng::seed_from_u64(9);
    let profile = profile(90, AiPersonality::Pragmatist);
    let mut taken_off: Vec<String> = Vec::new();

    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        for cmd in ai_decide(&state, Side::Home, &profile, &mut rng) {
            if let MatchCommand::Substitute {
                ref player_off_id,
                ref player_on_id,
                ..
            } = cmd
            {
                assert!(
                    !taken_off.contains(player_on_id),
                    "the manager asked {player_on_id} to come back on at minute {} \
                     after taking him off. He is on the bench because he is finished.",
                    state.minute()
                );
                taken_off.push(player_off_id.clone());
            }
            let _ = state.apply_command(cmd);
        }
    }

    assert!(
        !taken_off.is_empty(),
        "the fixture is meant to force at least one substitution; it forced none, \
         so the assertion above never ran"
    );
}

// ---------------------------------------------------------------------------
// Five substitutions are five substitutions
// ---------------------------------------------------------------------------

/// Eight players, two of each position, so a side can keep going back to it.
fn deep_bench(prefix: &str, skill: u8) -> Vec<PlayerData> {
    let mut all = Vec::new();
    for spare in 0..2 {
        for (tag, position) in [
            ("gk", Position::Goalkeeper),
            ("def", Position::Defender),
            ("mid", Position::Midfielder),
            ("fwd", Position::Forward),
        ] {
            all.push(player(
                &format!("{prefix}_sub_{tag}{spare}"),
                position,
                skill,
                100,
            ));
        }
    }
    all
}

/// The laws allow five; the tactical branches counted to three.
///
/// `max_subs` has been 5 on `LiveMatchState` all along, and the fatigue branch
/// respected it — but the two branches that exist for exactly this situation,
/// chasing a game and protecting a lead, were both written `subs_made < 3`. A
/// side two goals down spent the last half hour with substitutions in its
/// pocket that the laws of the game said it could use.
#[test]
fn a_side_chasing_the_game_uses_more_than_three_substitutions() {
    let mut state = LiveMatchState::new(
        team("home", eleven("home", 60, 100)),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        deep_bench("home", 55),
        deep_bench("away", 55),
        false,
    );

    let mut rng = StdRng::seed_from_u64(3);
    let manager = profile(90, AiPersonality::Pragmatist);
    let mut made = 0usize;

    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        state.test_set_score(0, 2);
        for cmd in ai_decide(&state, Side::Home, &manager, &mut rng) {
            let is_substitution = matches!(cmd, MatchCommand::Substitute { .. });
            if state.apply_command(cmd).is_ok() && is_substitution {
                made += 1;
            }
        }
    }

    assert!(
        made > 3,
        "two goals down for the whole match with a bench of eight, the manager \
         made {made} substitutions out of the five he is allowed"
    );
}

// ---------------------------------------------------------------------------
// The nine dials underneath the play style
// ---------------------------------------------------------------------------

/// The rule the ration counts by is the engine's own, `ai::under_priced_dials`:
/// one copy, which the between-match review in `ofm_core` asks as well. This
/// pins what it counts, setting by setting, so the tests below can use it
/// rather than keep a second copy of the rule to check it against.
#[test]
fn the_ration_counts_exactly_the_four_under_priced_dials() {
    let plan = |change: fn(&mut TacticsConfig)| {
        let mut tactics = TacticsConfig::default();
        change(&mut tactics);
        under_priced_dials(&tactics)
    };
    assert_eq!(plan(|_| {}), 0, "the default plan holds none");

    // Each of the four, alone.
    assert_eq!(plan(|t| t.defensive_line = DefensiveLine::VeryLow), 1);
    assert_eq!(plan(|t| t.defensive_line = DefensiveLine::Low), 1);
    assert_eq!(plan(|t| t.defensive_shape = DefensiveShape::Compact), 1);
    assert_eq!(plan(|t| t.width = TacticsPitchWidth::Narrow), 1);
    assert_eq!(
        plan(|t| t.counter_press_duration = CounterPressDuration::Long),
        1
    );

    // Their opposites and neighbours are not under-priced.
    assert_eq!(plan(|t| t.defensive_line = DefensiveLine::High), 0);
    assert_eq!(plan(|t| t.defensive_shape = DefensiveShape::Stretched), 0);
    assert_eq!(plan(|t| t.width = TacticsPitchWidth::Wide), 0);
    assert_eq!(
        plan(|t| t.counter_press_duration = CounterPressDuration::Short),
        0
    );

    assert_eq!(
        plan(|t| {
            t.defensive_line = DefensiveLine::Low;
            t.defensive_shape = DefensiveShape::Compact;
            t.width = TacticsPitchWidth::Narrow;
            t.counter_press_duration = CounterPressDuration::Long;
        }),
        4
    );
}

/// Play out a stuck scoreline and hand back every dial the home manager turned,
/// paired with the plan as it stood after he turned it.
fn dials_turned_at(
    home: TeamData,
    home_goals: u8,
    away_goals: u8,
    profile: &AiProfile,
) -> Vec<(TacticalDial, TacticsConfig)> {
    let mut state = LiveMatchState::new(
        home,
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 55),
        bench("away", 55),
        false,
    );

    let mut rng = StdRng::seed_from_u64(13);
    let mut turned = Vec::new();

    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        state.test_set_score(home_goals, away_goals);
        for cmd in ai_decide(&state, Side::Home, profile, &mut rng) {
            let turn = match cmd {
                MatchCommand::ChangeTacticalDial { dial, .. } => Some(dial),
                _ => None,
            };
            let _ = state.apply_command(cmd);
            if let Some(dial) = turn {
                turned.push((dial, state.snapshot().home_team.tactics.clone()));
            }
        }
    }

    turned
}

/// A side already playing the right way had nothing left to say.
///
/// `ChangePlayStyle` is the only tactical instruction the AI could give, and it
/// is a label for a whole approach: a side that is already Attacking and two
/// goals down would emit it, find it equal to what it is already doing, and
/// send nothing. "Push the line up" and "start the whole side attacking" are
/// different instructions, and only one of them was available.
#[test]
fn a_side_already_attacking_still_has_something_to_change() {
    let mut home = team("home", eleven("home", 60, 100));
    home.play_style = PlayStyle::Attacking;

    let turned = dials_turned_at(home, 0, 2, &profile(90, AiPersonality::Pragmatist));

    assert!(
        !turned.is_empty(),
        "two goals down all match, already set up to attack, and the manager \
         never changed a single instruction"
    );
}

/// The blueprints ration the four dials the engine gives away, at most two per
/// club. A manager free to turn them at eighty minutes would undo between the
/// whistles what the weekly review rations between matches — and "see out the
/// lead" reaches for two of the four by name.
#[test]
fn no_instruction_from_the_touchline_breaks_the_ration() {
    let mut home = team("home", eleven("home", 60, 100));
    // Already spending its whole allowance, the way a Counter or Defensive
    // blueprint does.
    home.play_style = PlayStyle::Defensive;
    home.tactics.defensive_line = DefensiveLine::Low;
    home.tactics.width = TacticsPitchWidth::Narrow;

    let turned = dials_turned_at(home, 2, 0, &profile(90, AiPersonality::Pragmatist));

    assert!(
        !turned.is_empty(),
        "a side two up at eighty minutes holding two of the four rationed dials \
         gave no instruction at all, so this test proves nothing about the ration"
    );
    for (dial, plan) in &turned {
        assert!(
            under_priced_dials(plan) <= MAX_UNDER_PRICED_DIALS,
            "{dial:?} left the side holding {} of the four dials the engine \
             under-prices: {plan:?}",
            under_priced_dials(plan)
        );
    }
}

// ---------------------------------------------------------------------------
// Somebody has to go in goal
// ---------------------------------------------------------------------------

/// Who keeps the home goal: the goalkeeper listed who has not been sent off.
fn home_keeper(state: &LiveMatchState) -> Option<String> {
    let snapshot = state.snapshot();
    snapshot
        .home_team
        .players
        .iter()
        .find(|p| p.position == Position::Goalkeeper && !snapshot.sent_off.contains(&p.id))
        .map(|keeper| keeper.id.clone())
}

/// What the home manager decides now, each order taken.
fn let_the_home_manager_decide(state: &mut LiveMatchState, rng: &mut StdRng) {
    let manager = profile(50, AiPersonality::Pragmatist);
    for cmd in ai_decide(state, Side::Home, &manager, rng) {
        state.apply_command(cmd).unwrap();
    }
}

/// A match under way, with `reserves` on the home bench.
fn under_way(reserves: Vec<PlayerData>, allows_extra_time: bool) -> (LiveMatchState, StdRng) {
    let mut state = LiveMatchState::new(
        team("home", eleven("home", 60, 100)),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        reserves,
        bench("away", 55),
        allows_extra_time,
    );
    let mut rng = StdRng::seed_from_u64(4);
    state.step_minute(&mut rng).unwrap(); // kick off
    (state, rng)
}

/// A dismissed goalkeeper is the one substitution no manager has to think
/// about: the match does not go on until somebody is in goal.
#[test]
fn a_side_whose_goalkeeper_is_sent_off_brings_on_its_reserve() {
    let (mut state, mut rng) = under_way(bench("home", 55), false);
    state.step_minute(&mut rng).unwrap();
    state.test_send_off("home_gk");

    let_the_home_manager_decide(&mut state, &mut rng);

    assert_eq!(home_keeper(&state).as_deref(), Some("home_sub_gk"));
    state.step_minute(&mut rng).unwrap();
}

/// A level cup tie at full time whose home keeper went off in the last minute, with `reserves` on
/// the home bench, once the home manager has answered for it and the match has gone on.
fn extra_time_after_losing_the_keeper(reserves: Vec<PlayerData>) -> LiveMatchState {
    let (mut state, mut rng) = under_way(reserves, true);
    state.test_set_phase(MatchPhase::FullTime);
    state.test_send_off("home_gk");
    assert!(state.step_minute(&mut rng).is_err());

    let_the_home_manager_decide(&mut state, &mut rng);

    state.step_minute(&mut rng).unwrap();
    state
}

/// Given a level cup tie at full time in which the home keeper went off in the last minute, with a
///       reserve keeper on the bench,
/// When the computer is asked what to do,
/// Then the reserve is in goal, and extra time begins.
#[test]
fn a_reserve_fills_a_goal_left_empty_at_full_time() {
    let state = extra_time_after_losing_the_keeper(bench("home", 55));

    assert_eq!(home_keeper(&state).as_deref(), Some("home_sub_gk"));
    assert_eq!(state.phase(), MatchPhase::ExtraTimeFirstHalf);
}

/// Given the same tie with nobody on the bench,
/// When the computer is asked what to do,
/// Then an outfielder is in goal, and extra time begins.
#[test]
fn an_outfielder_fills_a_goal_left_empty_at_full_time_without_a_bench() {
    let state = extra_time_after_losing_the_keeper(vec![]);

    assert_eq!(home_keeper(&state).as_deref(), Some("home_def0"));
    assert_eq!(state.phase(), MatchPhase::ExtraTimeFirstHalf);
}

/// A side the computer takes over with a defender in goal for a keeper sent off, with `reserves`
/// on the bench, once the computer has decided.
fn taken_over_with_a_defender_in_goal(reserves: Vec<PlayerData>) -> LiveMatchState {
    let (mut state, mut rng) = under_way(reserves, false);
    state.step_minute(&mut rng).unwrap();
    state.test_send_off("home_gk");
    state
        .apply_command(MatchCommand::PutInGoal {
            side: Side::Home,
            player_id: "home_def0".to_string(),
        })
        .unwrap();

    let_the_home_manager_decide(&mut state, &mut rng);
    state
}

/// Given a side the computer takes over with a defender in goal for a keeper sent off, and a
///       reserve keeper on the bench,
/// When the computer is asked what to do,
/// Then the reserve is in goal, and the defender still on the pitch: somebody else made way.
#[test]
fn a_reserve_goalkeeper_relieves_the_outfielder_in_goal() {
    let state = taken_over_with_a_defender_in_goal(bench("home", 55));

    assert_eq!(home_keeper(&state).as_deref(), Some("home_sub_gk"));
    let players = &state.team(Side::Home).players;
    assert!(players.iter().any(|player| player.id == "home_def0"));
}

/// Given the same side without a reserve keeper on the bench,
/// When the computer is asked what to do,
/// Then it leaves the defender in goal.
#[test]
fn an_outfielder_stays_in_goal_without_a_reserve_goalkeeper() {
    let mut reserves = bench("home", 55);
    reserves.retain(|player| player.position != Position::Goalkeeper);

    let state = taken_over_with_a_defender_in_goal(reserves);

    assert_eq!(home_keeper(&state).as_deref(), Some("home_def0"));
}

// ---------------------------------------------------------------------------
// Who comes off
// ---------------------------------------------------------------------------

/// The victim used to be chosen by where the squad list happened to put him:
/// `candidates.last()` for a chasing substitution, `forwards.first()` for a
/// defensive one. Squad order is an artefact of how the side was assembled, so
/// the same player came off every match and it was never the tired one.
///
/// The manager here is at the top of the experience range, where the close-call
/// misjudgement never fires — this is about who he is aiming at, not about how
/// often he misses.
#[test]
fn the_player_taken_off_is_the_one_with_least_left_to_give() {
    let mut starters = eleven("home", 60, 100);
    // Fifteen points down on the rest of them: comfortably the most spent
    // player on the pitch, and comfortably clear of the fatigue threshold all
    // match, so this is the chasing substitution choosing a victim rather than
    // the exhaustion branch firing.
    for p in starters.iter_mut() {
        if p.id == "home_mid0" {
            p.condition = 85;
        }
    }

    let mut state = LiveMatchState::new(
        team("home", starters),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 55),
        bench("away", 55),
        false,
    );

    let mut rng = StdRng::seed_from_u64(5);
    let manager = profile(100, AiPersonality::Pragmatist);

    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        state.test_set_score(0, 2);
        for cmd in ai_decide(&state, Side::Home, &manager, &mut rng) {
            if let MatchCommand::Substitute {
                ref player_off_id, ..
            } = cmd
            {
                assert_eq!(
                    player_off_id, "home_mid0",
                    "the manager took off {player_off_id}, who was as fresh as \
                     everyone else, and left the one player who had been running \
                     on empty since kick-off out there"
                );
                return;
            }
        }
    }

    panic!("two goals down for a whole match and not one substitution was made");
}

/// Given a home defender out on his feet, and a bench with no defender on it: a midfielder rated
/// 72 who is out of position at the back (0.90) and one rated 68 who can play there (0.967),
/// When the manager replaces the tired defender,
/// Then the 68 comes on: at the back he brings 68 x 0.967 = 65.8, the 72 only 72 x 0.90 = 64.8.
#[test]
fn a_substitute_from_another_line_is_chosen_by_what_he_brings_to_it() {
    let mut starters = eleven("home", 60, 100);
    for p in starters.iter_mut() {
        if p.id == "home_def0" {
            p.condition = 20;
        }
    }
    let mut misplaced = player("home_sub_mid_72", Position::Midfielder, 72, 100);
    misplaced.line_familiarity[1] = 0.90;
    let mut familiar = player("home_sub_mid_68", Position::Midfielder, 68, 100);
    familiar.line_familiarity[1] = 1.0 - 0.10 / 3.0;

    let mut state = LiveMatchState::new(
        team("home", starters),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        vec![misplaced, familiar],
        bench("away", 55),
        false,
    );
    let mut rng = StdRng::seed_from_u64(5);
    let manager = profile(100, AiPersonality::Pragmatist);

    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        for cmd in ai_decide(&state, Side::Home, &manager, &mut rng) {
            if let MatchCommand::Substitute {
                ref player_off_id,
                ref player_on_id,
                ..
            } = cmd
            {
                assert_eq!(player_off_id, "home_def0");
                assert_eq!(
                    player_on_id, "home_sub_mid_68",
                    "the manager brought on {player_on_id} at the back"
                );
                return;
            }
        }
    }

    panic!("the exhausted defender was never replaced");
}

// ---------------------------------------------------------------------------
// A manager who is ahead sees the lead out; one who presses wants a presser
// ---------------------------------------------------------------------------

/// Play out a match with the score pinned at `home_goals`–`away_goals` from kick-off, applying
/// whatever the home manager decides, and hand back the substitutions the match accepted, in
/// order, as (off, on).
fn home_substitutions(
    mut state: LiveMatchState,
    home_goals: u8,
    away_goals: u8,
    manager: &AiProfile,
) -> Vec<(String, String)> {
    let mut rng = StdRng::seed_from_u64(5);
    let mut made = Vec::new();
    loop {
        if play_minute(&mut state, &mut rng).is_finished {
            break;
        }
        state.test_set_score(home_goals, away_goals);
        for cmd in ai_decide(&state, Side::Home, manager, &mut rng) {
            let pair = match &cmd {
                MatchCommand::Substitute {
                    player_off_id,
                    player_on_id,
                    ..
                } => Some((player_off_id.clone(), player_on_id.clone())),
                _ => None,
            };
            // Only a substitution the match accepted happened.
            if state.apply_command(cmd).is_ok() {
                made.extend(pair);
            }
        }
    }
    made
}

/// Given a home side a goal up all match, one of its two forwards (home_fwd1) more spent than
/// anyone else on the pitch, and a bench with one player in each position,
/// When the manager looks up at eighty minutes to see the lead out,
/// Then he takes that forward off for the defender on the bench.
#[test]
fn a_side_seeing_out_a_lead_brings_a_defender_on_for_its_most_spent_forward() {
    let mut starters = eleven("home", 60, 100);
    for p in starters.iter_mut() {
        if p.id == "home_fwd1" {
            p.condition = 85;
        }
    }
    let state = LiveMatchState::new(
        team("home", starters),
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 55),
        bench("away", 55),
        false,
    );

    let made = home_substitutions(state, 1, 0, &profile(100, AiPersonality::Pragmatist));

    assert_eq!(
        made.first(),
        Some(&("home_fwd1".to_string(), "home_sub_def".to_string())),
        "a goal up at eighty, the manager's substitutions were {made:?}"
    );
}

/// Given a home side a goal up all match in a 4-5-1, its lone forward fresh enough to finish it,
/// When the manager looks up at eighty minutes to see the lead out,
/// Then he leaves the forward on: somebody has to chase the clearances, so no defender comes on
/// for him.
#[test]
fn a_side_seeing_out_a_lead_keeps_its_last_forward_up_front() {
    let mut starters = eleven("home", 60, 100);
    for p in starters.iter_mut() {
        if p.id == "home_fwd1" {
            p.position = Position::Midfielder;
        }
    }
    let mut home = team("home", starters);
    home.formation = "4-5-1".to_string();
    let state = LiveMatchState::new(
        home,
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench("home", 55),
        bench("away", 55),
        false,
    );

    let made = home_substitutions(state, 1, 0, &profile(100, AiPersonality::Pragmatist));

    assert!(
        !made
            .iter()
            .any(|(off, on)| off == "home_fwd0" && on == "home_sub_def"),
        "the manager took his only forward off for a defender: {made:?}"
    );
}

/// A bench with two forwards: the better one (65) plays a standard role, the other (55) is a
/// pressing forward.
fn bench_with_a_pressing_forward() -> Vec<PlayerData> {
    let mut presser = player("home_sub_presser", Position::Forward, 55, 100);
    presser.role = PlayerRole::PressingForward;
    let mut all = bench("home", 55);
    all.retain(|p| p.position != Position::Forward);
    all.push(player("home_sub_best_fwd", Position::Forward, 65, 100));
    all.push(presser);
    all
}

/// Two goals down all match, as `play_style`, against the pressing-forward bench: who comes on
/// first.
fn first_forward_on_when_chasing(play_style: PlayStyle) -> Option<String> {
    let mut home = team("home", eleven("home", 60, 100));
    home.play_style = play_style;
    let state = LiveMatchState::new(
        home,
        team("away", eleven("away", 60, 100)),
        MatchConfig::default(),
        bench_with_a_pressing_forward(),
        bench("away", 55),
        false,
    );
    home_substitutions(state, 0, 2, &profile(100, AiPersonality::Pragmatist))
        .into_iter()
        .map(|(_, on)| on)
        .next()
}

/// Given a HighPress side two goals down, with a 65-rated forward on the bench and a 55-rated
/// pressing forward,
/// When the manager brings on a forward to chase the game,
/// Then he brings on the pressing forward: a side that presses wants a forward who presses.
#[test]
fn a_pressing_side_chasing_the_game_brings_on_a_pressing_forward() {
    assert_eq!(
        first_forward_on_when_chasing(PlayStyle::HighPress).as_deref(),
        Some("home_sub_presser")
    );
}

/// Given a Balanced side in the same position, with the same bench,
/// When the manager brings on a forward to chase the game,
/// Then he brings on the better forward: the pressing role is only a preference for a side that
/// presses.
#[test]
fn a_side_that_does_not_press_chasing_the_game_brings_on_its_best_forward() {
    assert_eq!(
        first_forward_on_when_chasing(PlayStyle::Balanced).as_deref(),
        Some("home_sub_best_fwd")
    );
}
