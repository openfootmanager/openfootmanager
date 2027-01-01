//! A match forfeited by a side that cannot field the seven players a match needs (#806, #1843).
//!
//! The kick-off gate tops a short club up from its academy and the free agents, so this takes a
//! world that has run out of players, which ordinary squad management exists to prevent. The day
//! still finishes: the match gets the score of a forfeit rather than staying scheduled in the past.
//! The season harness fails such a run, by its rule that a completed club match has a report.

use crate::game::Game;
use domain::league::{FixtureStatus, MatchResult, UnplayedReason};
use domain::message::ContextMatchResult;

/// Whether a side with `players` in its eleven may start a match. One that may not forfeits it, as
/// the engine would abandon the match in its first minute.
pub(crate) fn has_enough_to_start(players: usize) -> bool {
    players >= engine::MIN_PLAYERS_ON_THE_PITCH
}

/// Gives fixture `idx` of the competition being played the score of a forfeit: 3-0 to the side that
/// can be fielded, 0-0 when neither can. In a knockout tie neither can play, the home side goes
/// through, as `MatchResult::advancing_is_home` has it for any level tie with no shootout.
///
/// No board judges it: nothing was played to hold against an expectation (#1509). A
/// match of the player's own club is told in their inbox, whichever way the day was played.
///
/// Returns whether the match was settled. One already settled, and one both sides could play, are
/// left as they are: something else kept such a match from starting.
pub(crate) fn settle_by_forfeit(game: &mut Game, idx: usize) -> bool {
    let Some((home, away)) = game
        .league
        .as_ref()
        .and_then(|league| league.fixtures.get(idx))
        .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
        .map(|fixture| (fixture.home_team_id.clone(), fixture.away_team_id.clone()))
    else {
        log::error!("[turn] the competition being played has no fixture {idx} still to play");
        return false;
    };
    let (home_is_short, away_is_short) =
        (!can_be_fielded(game, &home), !can_be_fielded(game, &away));
    if !home_is_short && !away_is_short {
        return false;
    }
    let (home_goals, away_goals) = engine::awarded_score((0, 0), home_is_short, away_is_short);
    let Some(league) = game.league.as_mut() else {
        return false;
    };
    let result = MatchResult {
        home_goals,
        away_goals,
        unplayed: Some(UnplayedReason::NoSideToField),
        ..MatchResult::default()
    };
    // No expectation is on the result, so no board moves.
    let _ = crate::settlement::settle_fixture(league, idx, (&home, &away), result);
    tell_the_player(game, idx);
    true
}

/// Writes to the player's inbox when fixture `idx`, which a side did not have the players to start
/// or to finish, is a match of their own club. The message is known by the fixture, so it is sent
/// once.
pub(super) fn tell_the_player(game: &mut Game, idx: usize) {
    let Some(club_id) = game.manager.team_id.clone() else {
        return;
    };
    let Some(fixture) = game
        .league
        .as_ref()
        .and_then(|league| league.fixtures.get(idx))
        .filter(|fixture| fixture.home_team_id == club_id || fixture.away_team_id == club_id)
    else {
        return;
    };
    let Some(result) = &fixture.result else {
        return;
    };
    let awarded = ContextMatchResult {
        home_team_id: fixture.home_team_id.clone(),
        away_team_id: fixture.away_team_id.clone(),
        home_team_name: game.team_name_or_id(&fixture.home_team_id),
        away_team_name: game.team_name_or_id(&fixture.away_team_id),
        home_goals: result.home_goals,
        away_goals: result.away_goals,
    };
    let date = game.clock.current_date.to_rfc3339();
    let message = match result.abandonment() {
        Some(abandonment) => crate::messages::match_abandoned_message(
            &fixture.id,
            awarded,
            abandonment,
            &club_id,
            &date,
        ),
        None => crate::messages::match_forfeited_message(&fixture.id, awarded, &club_id, &date),
    };
    crate::inbox::emit(game, message);
}

/// Whether `club_id` has enough players to line up, by the pick kick-off makes.
fn can_be_fielded(game: &Game, club_id: &str) -> bool {
    let club = crate::match_day_eligibility::club_players(&game.players, club_id);
    has_enough_to_start(
        super::squad::match_day_selection(game, club_id, &club, None)
            .eleven
            .len(),
    )
}

#[cfg(test)]
mod tests {
    use super::settle_by_forfeit;
    use crate::game::Game;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use domain::league::{CompetitionScope, CompetitionType, FixtureStatus, League};

    /// A cup of four clubs, "a" drawn at home to "b" and "c" to "d", in which `without_players`
    /// have nobody left and there is no free agent to sign.
    fn game_in_a_cup(without_players: &[&str]) -> Game {
        let clubs = ["a", "b", "c", "d"];
        let players = clubs
            .iter()
            .filter(|club| !without_players.contains(club))
            .flat_map(|club| natural_eleven(&format!("{club}-p"), club, 65))
            .collect();
        let mut game = game_with_user_at_user(clubs.map(club_in_442).into(), players);
        game.league = Some(crate::schedule::generate_knockout_cup(
            "Cup",
            2026,
            &clubs.map(String::from),
            game.clock.now(),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        ));
        game
    }

    fn play_ties(game: &mut Game, count: usize) {
        for idx in 0..count {
            crate::turn::simulate_single_match_with_capture(game, idx, None, &mut |_| {});
        }
    }

    fn cup(game: &Game) -> &League {
        game.league.as_ref().expect("the cup")
    }

    /// Given two semi-finals, the away side of one and the home side of the other with nobody left
    /// When both are due
    /// Then the two sides that can play meet in the final
    #[test]
    fn the_side_that_can_play_goes_through_a_forfeited_cup_tie() {
        let mut game = game_in_a_cup(&["b", "c"]);

        play_ties(&mut game, 2);

        let final_tie = cup(&game).fixtures.get(2).expect("the final is drawn");
        assert_eq!(
            (&*final_tie.home_team_id, &*final_tie.away_team_id),
            ("a", "d")
        );
    }

    /// Given two level semi-finals, and the home side of each left with six players
    /// When their reports are applied
    /// Then the two away sides meet in the final, with no shootout
    #[test]
    fn the_other_side_goes_through_an_abandoned_cup_tie() {
        let mut game = game_in_a_cup(&[]);
        let goal = |side| {
            engine::MatchEvent::new(20, engine::EventType::Goal, side, engine::Zone::Midfield)
        };
        let abandoned = engine::MatchReport::from_events(
            vec![
                goal(engine::Side::Home),
                goal(engine::Side::Away),
                engine::MatchEvent::new(
                    88,
                    engine::EventType::MatchAbandoned,
                    engine::Side::Home,
                    engine::Zone::Midfield,
                ),
            ],
            50,
            50,
            88,
        );

        for (idx, (home, away)) in [("a", "b"), ("c", "d")].into_iter().enumerate() {
            crate::turn::apply_match_report(&mut game, idx, home, away, &abandoned);
        }

        let final_tie = cup(&game).fixtures.get(2).expect("the final is drawn");
        assert_eq!(
            (&*final_tie.home_team_id, &*final_tie.away_team_id),
            ("b", "d")
        );
    }

    /// Given a cup in which no club has anybody left
    /// When every tie is due
    /// Then each home side goes through without a made-up shootout, and the edition is complete, so
    ///      the cup can be renewed
    #[test]
    fn a_cup_nobody_can_play_is_still_finished() {
        let mut game = game_in_a_cup(&["a", "b", "c", "d"]);

        play_ties(&mut game, 3);

        let cup = cup(&game);
        assert!(cup.fixtures.iter().all(|tie| {
            tie.result
                .as_ref()
                .is_some_and(|result| result.home_penalties.is_none())
        }));
        let proof = crate::competition_completion::verify_completed_edition(cup, None)
            .expect("the edition is complete");
        assert_eq!(proof.champion_id.as_deref(), Some("a"));
    }

    /// Given a tie already settled as a forfeit
    /// When it is asked to be settled again, now that both sides are short
    /// Then nothing is settled and the first result stands
    #[test]
    fn a_match_already_settled_is_not_forfeited_again() {
        let mut game = game_in_a_cup(&["b"]);
        assert!(settle_by_forfeit(&mut game, 0), "the first call settles it");
        game.players.clear();

        assert!(!settle_by_forfeit(&mut game, 0), "the second does not");

        let result = cup(&game).fixtures[0].result.as_ref();
        assert_eq!(
            result.map(|result| (result.home_goals, result.away_goals)),
            Some((3, 0))
        );
    }

    /// Given a tie both sides have an eleven for
    /// When it is asked to be settled by forfeit
    /// Then it is left to be played: a match that can be played is never forfeited
    #[test]
    fn a_match_both_sides_can_play_is_not_forfeited() {
        let mut game = game_in_a_cup(&[]);

        assert!(!settle_by_forfeit(&mut game, 0), "nothing was settled");

        let tie = &cup(&game).fixtures[0];
        assert_eq!(tie.status, FixtureStatus::Scheduled);
        assert!(tie.result.is_none());
    }
}
