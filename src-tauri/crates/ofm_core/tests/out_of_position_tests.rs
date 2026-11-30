//! A player fielded out of position plays worse in a club match than the same player at home,
//! through the path the user's own live match takes.
//!
//! Each test plays two arms whose sides are identical but for where their players are naturally
//! at home: every attribute is the same, so before the handicap the two arms played exactly the
//! same matches, and every delta below was zero.

use chrono::{TimeZone, Utc};
use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League, StandingEntry};
use domain::manager::Manager;
use domain::player::{Player, PlayerAttributes, Position};
use domain::team::Team;
use engine::{EventType, MatchCommand, Side};
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::live_match_manager::{self, LiveMatchSession, MatchMode};

const MATCHES: u64 = 600;

fn attributes() -> PlayerAttributes {
    PlayerAttributes {
        pace: 65,
        stamina: 65,
        strength: 65,
        agility: 65,
        passing: 65,
        shooting: 65,
        tackling: 65,
        dribbling: 65,
        defending: 65,
        positioning: 65,
        vision: 65,
        decisions: 65,
        composure: 65,
        aggression: 65,
        teamwork: 65,
        leadership: 65,
        handling: 65,
        reflexes: 65,
        aerial: 65,
    }
}

/// A player of `team_id` whose natural position is `position`; every attribute is the same.
fn player(team_id: &str, id: &str, position: Position) -> Player {
    let id = format!("{team_id}_{id}");
    let mut player = Player::new(
        id.clone(),
        id.clone(),
        id,
        "1995-01-01".to_string(),
        "England".to_string(),
        position,
        attributes(),
    );
    player.team_id = Some(team_id.to_string());
    player.condition = 100;
    player.fitness = 75;
    player
}

/// A side at home in every slot of a 4-4-2.
fn natural_side(team_id: &str) -> Vec<Player> {
    use Position::*;
    [
        ("gk", Goalkeeper),
        ("lb", LeftBack),
        ("cb1", CenterBack),
        ("cb2", CenterBack),
        ("rb", RightBack),
        ("lm", LeftMidfielder),
        ("cm1", CentralMidfielder),
        ("cm2", CentralMidfielder),
        ("rm", RightMidfielder),
        ("st1", Striker),
        ("st2", Striker),
    ]
    .into_iter()
    .map(|(id, position)| player(team_id, id, position))
    .collect()
}

/// The natural side with its four defenders replaced by strikers alike in every attribute.
fn strikers_at_the_back(team_id: &str) -> Vec<Player> {
    let mut side = natural_side(team_id);
    for player in side
        .iter_mut()
        .filter(|player| player.natural_position.to_group_position() == Position::Defender)
    {
        *player = self::player(
            team_id,
            &format!("{}_striker", player.id),
            Position::Striker,
        );
    }
    side
}

fn club(id: &str) -> Team {
    Team::new(
        id.to_string(),
        format!("{id} FC"),
        id[..3].to_uppercase(),
        "England".to_string(),
        "London".to_string(),
        "Stadium".to_string(),
        30_000,
    )
}

/// The user's club alpha, with the players `alpha`, at home to bravo, a natural side. Alpha's
/// first eleven players are its saved starting XI, in the formation's slot order (goalkeeper,
/// left-back, two centre-backs, right-back, left, two central and right midfielders, two
/// strikers), so each plays exactly the slot it is listed for; the rest are its bench.
fn game(seed: u64, alpha: Vec<Player>) -> Game {
    let mut alpha_club = club("alpha");
    alpha_club.starting_xi_ids = alpha
        .iter()
        .take(11)
        .map(|player| player.id.clone())
        .collect();
    let date = Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap();
    let mut manager = Manager::new(
        "mgr".to_string(),
        "Probe".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("alpha".to_string());
    let mut players = alpha;
    players.extend(natural_side("bravo"));
    let league = League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: "2025-06-15".to_string(),
            home_team_id: "alpha".to_string(),
            away_team_id: "bravo".to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            ..Default::default()
        }],
        standings: vec![
            StandingEntry::new("alpha".to_string()),
            StandingEntry::new("bravo".to_string()),
        ],
        ..Default::default()
    };
    let mut game = Game::new(
        GameClock::new(date),
        manager,
        vec![alpha_club, club("bravo")],
        players,
        vec![],
        vec![],
    );
    game.league = Some(league);
    game.seed = seed;
    game
}

/// What bravo (away) did against alpha over every match.
#[derive(Default)]
struct Against {
    duels_won: u32,
    duels_tackled: u32,
    goals: u32,
    saved: u32,
}

impl Against {
    /// bravo's won attacking-third duels against those won or lost to a tackle.
    fn duel_rate(&self) -> f64 {
        f64::from(self.duels_won) / f64::from(self.duels_won + self.duels_tackled)
    }

    /// bravo's goals against its goals and saved shots.
    fn conversion(&self) -> f64 {
        f64::from(self.goals) / f64::from(self.goals + self.saved)
    }
}

/// Plays alpha, built by `alpha`, against bravo over every seed; `before_kick_off` acts on the
/// session first.
fn against(
    matches: u64,
    alpha: &dyn Fn() -> Vec<Player>,
    before_kick_off: &dyn Fn(&mut LiveMatchSession),
) -> Against {
    let mut against = Against::default();
    for seed in 0..matches {
        let mut session =
            live_match_manager::create_live_match(&game(seed, alpha()), 0, MatchMode::Live, false)
                .expect("the fixture starts");
        before_kick_off(&mut session);
        session.run_to_completion();
        for event in session
            .snapshot()
            .events
            .iter()
            .filter(|event| event.side == Side::Away)
        {
            match event.event_type {
                EventType::Dribble => against.duels_won += 1,
                EventType::DribbleTackled => against.duels_tackled += 1,
                EventType::Goal => against.goals += 1,
                EventType::ShotSaved => against.saved += 1,
                _ => {}
            }
        }
    }
    against
}

fn nothing(_: &mut LiveMatchSession) {}

// The out-of-position factor (0.90) on a defender's rating moves an opponent's duel rate by about
// +0.024 between these identical 65-rated sides at the default home advantage, and on a
// goalkeeper's rating moves its conversion on target by about +0.043 (conversion is
// base + (shooter - keeper) / 150, and the keeper loses a tenth of about 65). The bands are half
// to one and a half times that; their floors are about three times the seed-to-seed noise at the
// matches each test plays. Before the handicap every delta was exactly zero.

/// Given the user's side with natural strikers playing all four defensive slots, alike in every
/// attribute to the natural defenders they replace,
/// When the side plays its club matches,
/// Then the opponent wins clearly more attacking-third duels against those defenders.
#[test]
fn strikers_fielded_in_defence_lose_more_duels_than_natural_defenders() {
    let natural = against(MATCHES, &|| natural_side("alpha"), &nothing);
    let misplaced = against(MATCHES, &|| strikers_at_the_back("alpha"), &nothing);
    let delta = misplaced.duel_rate() - natural.duel_rate();
    assert!(
        (0.012..=0.036).contains(&delta),
        "the opponent's duel rate moved {delta:+.4}"
    );
}

/// Given the user's side with no goalkeeper, so a natural centre-back alike in every attribute
/// keeps goal,
/// When the side plays its club matches,
/// Then the opponent converts more of its shots on target than against a natural goalkeeper.
#[test]
fn an_outfielder_in_goal_saves_less_than_a_natural_goalkeeper() {
    let without_a_keeper = || {
        let mut side = natural_side("alpha");
        side[0] = player("alpha", "cb3", Position::CenterBack);
        side
    };
    let natural = against(2 * MATCHES, &|| natural_side("alpha"), &nothing);
    let outfielder = against(2 * MATCHES, &without_a_keeper, &nothing);
    let delta = outfielder.conversion() - natural.conversion();
    assert!(
        (0.022..=0.065).contains(&delta),
        "the opponent's conversion moved {delta:+.4}"
    );
}

const DEFENDERS: [&str; 4] = ["lb", "cb1", "cb2", "rb"];

/// Given the user's side with four natural strikers on the bench, alike in every attribute to the
/// four natural defenders on the other arm's bench,
/// When the four substitutes come on for the back four before kick-off,
/// Then the opponent wins clearly more attacking-third duels against the strikers at the back.
#[test]
fn strikers_brought_on_in_defence_play_at_the_defences_cost() {
    let with_on_the_bench = |position: Position| {
        move || {
            let mut side = natural_side("alpha");
            for defender in DEFENDERS {
                side.push(player(
                    "alpha",
                    &format!("sub_{defender}"),
                    position.clone(),
                ));
            }
            side
        }
    };
    let bring_on_the_subs = |session: &mut LiveMatchSession| {
        for defender in DEFENDERS {
            session
                .apply_command(MatchCommand::Substitute {
                    side: Side::Home,
                    player_off_id: format!("alpha_{defender}"),
                    player_on_id: format!("alpha_sub_{defender}"),
                })
                .expect("the substitute is on the bench");
        }
    };
    let natural = against(
        MATCHES,
        &with_on_the_bench(Position::CenterBack),
        &bring_on_the_subs,
    );
    let misplaced = against(
        MATCHES,
        &with_on_the_bench(Position::Striker),
        &bring_on_the_subs,
    );
    let delta = misplaced.duel_rate() - natural.duel_rate();
    assert!(
        (0.012..=0.036).contains(&delta),
        "the opponent's duel rate moved {delta:+.4}"
    );
}

// ---------------------------------------------------------------------------
// A swap before kick-off: the familiarity of the slot a player is swapped into
// ---------------------------------------------------------------------------

/// `line_familiarity`'s defence entry.
const DEF: usize = 1;
/// The factor at a position a player can play: another position in his own line.
const CAN_PLAY: f64 = 1.0 - 0.10 / 3.0;

/// The user's match at kick-off, with alpha built from `alpha`.
fn at_kick_off(alpha: Vec<Player>) -> LiveMatchSession {
    live_match_manager::create_live_match(&game(1, alpha), 0, MatchMode::Live, false)
        .expect("the fixture starts")
}

/// The familiarity the engine carries for alpha's `id`, in the eleven or on the bench.
fn familiarity_of(session: &LiveMatchSession, id: &str) -> [f64; 4] {
    let snapshot = session.snapshot();
    snapshot
        .home_team
        .players
        .iter()
        .chain(&snapshot.home_bench)
        .find(|player| player.id == id)
        .map(|player| player.line_familiarity)
        .expect("the player is in the match")
}

fn swap(session: &mut LiveMatchSession, off: &str, on: &str) -> Result<(), String> {
    session.apply_command(MatchCommand::PreMatchSwap {
        side: Side::Home,
        player_off_id: off.to_string(),
        player_on_id: on.to_string(),
    })
}

/// Given alpha's natural side and a natural right-back on the bench, who carries his best in
/// defence there (1.0, he has no slot yet),
/// When the manager swaps him in for the left-back before kick-off,
/// Then he plays defence at a right-back's factor at left-back, a position he can play
/// (1 - 0.10 / 3), and takes the left-back's slot.
#[test]
fn a_bench_player_swapped_in_before_kick_off_plays_at_his_new_slots_factor() {
    let mut alpha = natural_side("alpha");
    alpha.push(player("alpha", "rb2", Position::RightBack));
    let mut session = at_kick_off(alpha);
    assert_eq!(familiarity_of(&session, "alpha_rb2")[DEF], 1.0);

    swap(&mut session, "alpha_lb", "alpha_rb2").expect("the swap is valid");

    assert_eq!(session.snapshot().home_team.players[1].id, "alpha_rb2");
    let defence = familiarity_of(&session, "alpha_rb2")[DEF];
    assert!(
        (defence - CAN_PLAY).abs() < 1e-12,
        "a right-back at left-back plays defence at {defence}"
    );
}

/// Given alpha's side with a natural right-back starting at left-back, who plays defence at that
/// slot's factor (1 - 0.10 / 3), and a natural left-back on the bench,
/// When the manager swaps the left-back in for him before kick-off,
/// Then on the bench the right-back carries his best in defence again, 1.0: a bench player has
/// no slot.
#[test]
fn a_starter_swapped_out_before_kick_off_goes_back_to_his_bench_familiarity() {
    let mut alpha = natural_side("alpha");
    alpha[1] = player("alpha", "rb_at_lb", Position::RightBack);
    alpha.push(player("alpha", "lb", Position::LeftBack));
    let mut session = at_kick_off(alpha);
    let at_left_back = familiarity_of(&session, "alpha_rb_at_lb")[DEF];
    assert!((at_left_back - CAN_PLAY).abs() < 1e-12);

    swap(&mut session, "alpha_rb_at_lb", "alpha_lb").expect("the swap is valid");

    assert_eq!(familiarity_of(&session, "alpha_rb_at_lb")[DEF], 1.0);
}

/// Given alpha's side with a natural right-back starting at left-back, at that slot's factor in
/// defence (1 - 0.10 / 3),
/// When the manager asks to swap him off for a player who is not on the bench,
/// Then the swap is refused with the engine's own error, and he keeps his slot's familiarity:
/// nothing is refitted for a swap that did not happen.
#[test]
fn a_refused_swap_before_kick_off_changes_no_familiarity() {
    let mut alpha = natural_side("alpha");
    alpha[1] = player("alpha", "rb_at_lb", Position::RightBack);
    let mut session = at_kick_off(alpha);
    let before = familiarity_of(&session, "alpha_rb_at_lb");

    let refused = swap(&mut session, "alpha_rb_at_lb", "alpha_nobody");

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.liveMatch.playerNotOnBench")
    );
    assert_eq!(familiarity_of(&session, "alpha_rb_at_lb"), before);
}

// ---------------------------------------------------------------------------
// A change of shape before kick-off: the familiarity of the slot a player now stands in
// ---------------------------------------------------------------------------

/// `line_familiarity`'s midfield entry.
const MID: usize = 2;

/// Alpha's natural 4-4-2, its left-back the best midfielder in the squad: moving from four at
/// the back to three, the shape's rebalancing takes him into midfield and leaves the right-back
/// at centre-back, the left-midfielder at defensive midfield.
fn natural_side_with_a_left_back_who_can_play_midfield() -> Vec<Player> {
    let mut alpha = natural_side("alpha");
    let left_back = &mut alpha[1];
    left_back.attributes.passing = 95;
    left_back.attributes.vision = 95;
    left_back.attributes.decisions = 95;
    alpha
}

fn change_shape(session: &mut LiveMatchSession, formation: &str) -> Result<(), String> {
    session.apply_command(MatchCommand::ChangeFormation {
        side: Side::Home,
        formation: formation.to_string(),
    })
}

/// Given alpha's natural 4-4-2 at kick-off, with its left-back about to be taken into midfield,
/// When the manager changes to a 3-5-2 before kick-off,
/// Then the right-back, now at centre-back, plays defence at a position he can play
/// (1 - 0.10 / 3), and the left-midfielder, now at defensive midfield, plays midfield at the same
/// factor: each at the familiarity of the slot he now stands in.
#[test]
fn a_change_of_shape_before_kick_off_refits_the_starters_to_their_new_slots() {
    let mut session = at_kick_off(natural_side_with_a_left_back_who_can_play_midfield());
    assert_eq!(familiarity_of(&session, "alpha_rb")[DEF], 1.0);
    assert_eq!(familiarity_of(&session, "alpha_lm")[MID], 1.0);

    change_shape(&mut session, "3-5-2").expect("the shape is valid");

    let eleven = session.snapshot().home_team.players;
    assert_eq!(
        eleven[3].id, "alpha_rb",
        "the right-back is the third centre-back"
    );
    assert_eq!(
        eleven[5].id, "alpha_lm",
        "the left-midfielder is at defensive midfield"
    );
    let at_centre_back = familiarity_of(&session, "alpha_rb")[DEF];
    let at_defensive_midfield = familiarity_of(&session, "alpha_lm")[MID];
    assert!(
        (at_centre_back - CAN_PLAY).abs() < 1e-12,
        "a right-back at centre-back plays defence at {at_centre_back}"
    );
    assert!(
        (at_defensive_midfield - CAN_PLAY).abs() < 1e-12,
        "a left-midfielder at defensive midfield plays midfield at {at_defensive_midfield}"
    );
}

/// Given alpha's natural 4-4-2 at kick-off,
/// When the manager changes to the shape it already has,
/// Then nobody moves, so nobody's familiarity changes.
#[test]
fn a_change_to_the_same_shape_before_kick_off_changes_no_familiarity() {
    let mut session = at_kick_off(natural_side_with_a_left_back_who_can_play_midfield());
    let before: Vec<[f64; 4]> = ["alpha_lb", "alpha_cb1", "alpha_rb", "alpha_lm", "alpha_st2"]
        .map(|id| familiarity_of(&session, id))
        .to_vec();

    change_shape(&mut session, "4-4-2").expect("the shape is valid");

    let after: Vec<[f64; 4]> = ["alpha_lb", "alpha_cb1", "alpha_rb", "alpha_lm", "alpha_st2"]
        .map(|id| familiarity_of(&session, id))
        .to_vec();
    assert_eq!(after, before);
}

/// Given alpha's natural 4-4-2, with the match under way,
/// When the manager changes to a 3-5-2,
/// Then the right-back keeps the familiarity of the slot he kicked off in: a match in play
/// carries each starter's kick-off slot (`PlayerData::line_familiarity`), as it does a substitute's
/// line.
#[test]
fn a_change_of_shape_in_play_leaves_the_kick_off_familiarity_alone() {
    let mut session = at_kick_off(natural_side_with_a_left_back_who_can_play_midfield());
    session.step();
    assert_ne!(
        session.match_state.phase(),
        engine::MatchPhase::PreKickOff,
        "the match is under way"
    );

    change_shape(&mut session, "3-5-2").expect("the shape is valid");

    assert_eq!(familiarity_of(&session, "alpha_rb")[DEF], 1.0);
}

/// The match's familiarity for a player who cannot play the line he stands in (0.90).
const CANNOT_PLAY: f64 = 0.90;

/// Given alpha's 4-4-2 with a natural right-back starting at left-back, the best midfielder in
/// the squad, who plays defence at that slot's factor (1 - 0.10 / 3),
/// When the manager changes to a 3-5-2 before kick-off and he is taken into midfield,
/// Then he leaves the defence line: his defence is no longer a slot's factor but his best, 1.0,
/// while in midfield, a line he cannot play, he plays at 0.90: a player moved across lines is
/// refitted in both.
#[test]
fn a_change_of_shape_that_moves_a_player_across_lines_refits_both_lines() {
    let mut alpha = natural_side("alpha");
    alpha[1] = player("alpha", "rb_at_lb", Position::RightBack);
    alpha[1].attributes.passing = 95;
    alpha[1].attributes.vision = 95;
    alpha[1].attributes.decisions = 95;
    let mut session = at_kick_off(alpha);
    let at_left_back = familiarity_of(&session, "alpha_rb_at_lb");
    assert!((at_left_back[DEF] - CAN_PLAY).abs() < 1e-12);
    assert!((at_left_back[MID] - CANNOT_PLAY).abs() < 1e-12);

    change_shape(&mut session, "3-5-2").expect("the shape is valid");

    let eleven = session.snapshot().home_team.players;
    let slot = eleven
        .iter()
        .position(|player| player.id == "alpha_rb_at_lb")
        .expect("he is in the eleven");
    assert!(
        slot > 3,
        "a 3-5-2's back line is slots 1 to 3, he is at {slot}"
    );
    let in_midfield = familiarity_of(&session, "alpha_rb_at_lb");
    assert_eq!(in_midfield[DEF], 1.0);
    assert!((in_midfield[MID] - CANNOT_PLAY).abs() < 1e-12);
}

/// Given alpha's natural 4-4-2 at kick-off,
/// When an agent sends a shape the game cannot lay out ("4-5-1-x" plays 4, 5 and 1 in the engine
/// while the slots are laid out as a 4-4-2),
/// Then it is refused with the formation's translation key, and the shape and every familiarity
/// are as they were.
#[test]
fn a_shape_the_game_cannot_lay_out_is_refused_and_changes_nothing() {
    let mut session = at_kick_off(natural_side_with_a_left_back_who_can_play_midfield());
    let before = familiarity_of(&session, "alpha_lm");

    let refused = change_shape(&mut session, "4-5-1-x");

    assert_eq!(
        refused.err().as_deref(),
        Some(ofm_core::custom_tactics::INVALID_FORMATION_ERROR)
    );
    assert_eq!(session.match_state.team(Side::Home).formation, "4-4-2");
    assert_eq!(familiarity_of(&session, "alpha_lm"), before);
}

/// The user's match at kick-off, with alpha built from `alpha` and its centre-midfield slot
/// (index 6) moved, or not, to defensive midfield.
fn at_kick_off_with_the_slot_moved(alpha: Vec<Player>, moved: bool) -> LiveMatchSession {
    let mut game = game(1, alpha);
    if moved {
        let mut slots = ofm_core::player_rating::formation_slots("4-4-2");
        slots[6] = Position::DefensiveMidfielder;
        game.teams
            .iter_mut()
            .find(|team| team.id == "alpha")
            .expect("alpha is in the game")
            .slot_positions = slots;
    }
    live_match_manager::create_live_match(&game, 0, MatchMode::Live, false)
        .expect("the fixture starts")
}

/// Given alpha's natural 4-4-2 with the manager having moved the first central-midfield slot to
/// defensive midfield, and a natural defensive midfielder on the bench,
/// When the manager swaps him in for the central midfielder before kick-off,
/// Then he plays midfield at his own position's factor, 1.0: the slot he took is a defensive
/// midfield slot, not a central one.
#[test]
fn a_bench_player_swapped_into_a_slot_the_manager_moved_plays_at_that_positions_factor() {
    let mut alpha = natural_side("alpha");
    alpha.push(player("alpha", "dm", Position::DefensiveMidfielder));
    let mut session = at_kick_off_with_the_slot_moved(alpha, true);

    swap(&mut session, "alpha_cm1", "alpha_dm").expect("the swap is valid");

    assert_eq!(session.snapshot().home_team.players[6].id, "alpha_dm");
    let midfield = familiarity_of(&session, "alpha_dm")[MID];
    assert!(
        (midfield - 1.0).abs() < 1e-12,
        "a defensive midfielder at a moved defensive-midfield slot plays midfield at {midfield}"
    );
}

/// Given the user's match waiting at kick-off, built with no slot moved, and the manager moving a
///       central-midfield slot to defensive midfield in the saved team afterwards
/// When the waiting match follows the saved slots
/// Then the central midfielder in that slot plays it at the "can play" factor: the match reads the
///      moved slot, as one built after the move does.
#[test]
fn a_slot_moved_while_the_match_waits_reaches_the_match() {
    let mut game = game(1, natural_side("alpha"));
    let mut session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false)
        .expect("the fixture starts");
    assert!((familiarity_of(&session, "alpha_cm1")[MID] - 1.0).abs() < 1e-12);

    let mut slots = ofm_core::player_rating::formation_slots("4-4-2");
    slots[6] = Position::DefensiveMidfielder;
    game.teams
        .iter_mut()
        .find(|team| team.id == "alpha")
        .expect("alpha is in the game")
        .slot_positions = slots;
    session
        .follow_saved_slots_before_kick_off(&game)
        .expect("the match follows");

    let midfield = familiarity_of(&session, "alpha_cm1")[MID];
    assert!(
        (midfield - CAN_PLAY).abs() < 1e-12,
        "a central midfielder at the moved slot plays midfield at {midfield}"
    );
}

/// Given the AI-run club bravo holding slots a previous manager moved (a central-midfield slot to
///       defensive midfield)
/// When the match is built
/// Then bravo lines up in the formation's own slots: its midfielder at slot 6 stands at home, as for
///      any club the user does not manage.
#[test]
fn an_ai_run_clubs_stored_moves_are_not_played_in_the_match() {
    let mut game = game(1, natural_side("alpha"));
    let mut slots = ofm_core::player_rating::formation_slots("4-4-2");
    slots[6] = Position::DefensiveMidfielder;
    game.teams
        .iter_mut()
        .find(|team| team.id == "bravo")
        .expect("bravo is in the game")
        .slot_positions = slots;

    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false)
        .expect("the fixture starts");

    let at_slot_six = &session.snapshot().away_team.players[6];
    assert!(
        (at_slot_six.line_familiarity[MID] - 1.0).abs() < 1e-12,
        "bravo's midfielder at slot 6 plays midfield at {}",
        at_slot_six.line_familiarity[MID]
    );
}

/// Given the AI-run club bravo holding slots a previous manager moved (a central-midfield slot to
///       defensive midfield)
/// When the match is built and bravo's player at that slot is asked to play an anchor man's role,
///      which only a defensive-midfield slot admits
/// Then the match refuses it: the slot bravo fields is the formation's own central midfield, in the
///      roles it admits as well as in the deployment.
#[test]
fn an_ai_run_clubs_stored_moves_do_not_admit_roles_in_the_match() {
    let mut game = game(1, natural_side("alpha"));
    let mut slots = ofm_core::player_rating::formation_slots("4-4-2");
    slots[6] = Position::DefensiveMidfielder;
    game.teams
        .iter_mut()
        .find(|team| team.id == "bravo")
        .expect("bravo is in the game")
        .slot_positions = slots;
    let mut session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false)
        .expect("the fixture starts");
    let at_slot_six = session.snapshot().away_team.players[6].id.clone();

    let asked = session.apply_command(MatchCommand::ChangePlayerRole {
        side: Side::Away,
        player_id: at_slot_six,
        role: engine::PlayerRole::AnchorMan,
    });

    assert!(
        asked.is_err(),
        "a central-midfield slot admits no anchor man"
    );
}

/// Given alpha's 4-4-2 at kick-off with the manager having moved a central-midfield slot to
/// defensive midfield, and a natural defensive midfielder on the bench,
/// When the manager changes the shape to a 4-3-3 and back to the 4-4-2 before kick-off, and then
///      swaps the midfielder in that slot for the defensive midfielder,
/// Then the moved slot is gone: a change of shape clears the moves (as the club's own
///      `change_formation` does), so he plays the formation's own central-midfield slot at the
///      "can play" factor and not the moved slot at 1.0.
#[test]
fn a_change_of_shape_before_kick_off_drops_the_slots_the_manager_moved() {
    let mut alpha = natural_side("alpha");
    alpha.push(player("alpha", "dm", Position::DefensiveMidfielder));
    let mut session = at_kick_off_with_the_slot_moved(alpha, true);

    change_shape(&mut session, "4-3-3").expect("the shape is valid");
    change_shape(&mut session, "4-4-2").expect("the shape is valid");
    let at_slot_six = session.snapshot().home_team.players[6].id.clone();
    swap(&mut session, &at_slot_six, "alpha_dm").expect("the swap is valid");

    let midfield = familiarity_of(&session, "alpha_dm")[MID];
    assert!(
        (midfield - CAN_PLAY).abs() < 1e-12,
        "back in a 4-4-2 the slot is central midfield again, and he plays it at {midfield}"
    );
}

/// The same swap with no slot moved: the slot is the formation's central midfield, a position a
/// defensive midfielder can play (1 - 0.10 / 3), so the moved slot above is what made the
/// difference.
#[test]
fn the_same_swap_into_a_central_midfield_slot_plays_at_a_can_play_factor() {
    let mut alpha = natural_side("alpha");
    alpha.push(player("alpha", "dm", Position::DefensiveMidfielder));
    let mut session = at_kick_off_with_the_slot_moved(alpha, false);

    swap(&mut session, "alpha_cm1", "alpha_dm").expect("the swap is valid");

    let midfield = familiarity_of(&session, "alpha_dm")[MID];
    assert!(
        (midfield - CAN_PLAY).abs() < 1e-12,
        "a defensive midfielder at central midfield plays midfield at {midfield}"
    );
}
