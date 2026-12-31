//! A match forfeited by a side with nobody to field (#806).
//!
//! The kick-off gate tops a short club up from its academy and the free agents, so this takes a
//! world that has run out of players, which ordinary squad management exists to prevent. The day
//! still finishes: the match gets the score of a forfeit rather than staying scheduled in the past.
//! The season harness fails such a run, by its rule that a completed club match has a report.

use crate::game::Game;
use domain::league::{MatchResult, UnplayedReason};

/// The goals awarded to a side whose opponent has nobody to field.
const FORFEIT_GOALS: u8 = 3;

/// Gives fixture `idx` of the competition being played the score of a forfeit: 3-0 to the side that
/// can be fielded, 0-0 when neither can. In a knockout tie neither can play, the home side goes
/// through, as `MatchResult::advancing_is_home` has it for any level tie with no shootout.
///
/// No board judges it: a side with nobody has no Club OVR to set an expectation from (#1509). A
/// match both sides could play is left as it is, since then something else kept it from starting.
pub(super) fn settle_by_forfeit(game: &mut Game, idx: usize) {
    let Some((home, away)) = game
        .league
        .as_ref()
        .and_then(|league| league.fixtures.get(idx))
        .map(|fixture| (fixture.home_team_id.clone(), fixture.away_team_id.clone()))
    else {
        log::error!("[turn] fixture {idx} is not in the competition being played");
        return;
    };
    let (home_goals, away_goals) = match (can_be_fielded(game, &home), can_be_fielded(game, &away))
    {
        (true, true) => return,
        (true, false) => (FORFEIT_GOALS, 0),
        (false, true) => (0, FORFEIT_GOALS),
        (false, false) => (0, 0),
    };
    let Some(league) = game.league.as_mut() else {
        return;
    };
    let result = MatchResult {
        home_goals,
        away_goals,
        unplayed: Some(UnplayedReason::NoSideToField),
        ..MatchResult::default()
    };
    // No expectation is on the result, so no board moves.
    let _ = crate::settlement::settle_fixture(league, idx, (&home, &away), result);
}

/// Whether `club_id` has anybody to line up, by the pick kick-off makes.
fn can_be_fielded(game: &Game, club_id: &str) -> bool {
    let club = crate::match_day_eligibility::club_players(&game.players, club_id);
    !super::squad::match_day_selection(game, club_id, &club, None)
        .eleven
        .is_empty()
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
            game.clock.current_date,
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

    /// Given a tie both sides have an eleven for
    /// When it is asked to be settled by forfeit
    /// Then it is left to be played: a match that can be played is never forfeited
    #[test]
    fn a_match_both_sides_can_play_is_not_forfeited() {
        let mut game = game_in_a_cup(&[]);

        settle_by_forfeit(&mut game, 0);

        let tie = &cup(&game).fixtures[0];
        assert_eq!(tie.status, FixtureStatus::Scheduled);
        assert!(tie.result.is_none());
    }
}
