//! At each season's rollover every board moves part of the way back toward the middle (#1514,
//! approved; the rest of #1514's season review is slice 9c of epic #1526).
//!
//! A board's satisfaction is cumulative, moved by every league match and every finance charge.
//! Without a way back, a season of finance charges at a club in permanent difficulty would carry
//! into the next and the next, and its manager would be sacked for his club's balance sheet
//! rather than his results (#1560).

use crate::game::Game;
use domain::board::PressureCause;
use std::collections::HashSet;

/// The share of the way back to the middle each board moves at a rollover: λ, chosen on the
/// calibration seeds (epic #1526, PR 6). It does not yet keep AI board sackings within the agreed
/// ceiling of 0.08 per club-season: AI clubs' income is not modelled yet (#669), and finance
/// charges are most of their boards' sackings. Re-picked once #669 lands (maintainer ruling,
/// 8 Dec 2026).
const ROLLOVER_DRIFT: f64 = 0.3;

/// The middle of the scale: a board neither pleased nor displeased.
const NEUTRAL: f64 = 50.0;

/// Moves the board of every manager employed at one of `clubs`, the user's and each AI manager's,
/// `ROLLOVER_DRIFT` of the way back toward the middle. Run once a season for each club, when its
/// season ends and after that day's sackings.
pub(crate) fn drift_toward_neutral(game: &mut Game, clubs: &HashSet<String>) {
    let mut moves = Vec::new();
    let finishes = |club_id: &String| clubs.contains(club_id);
    if let Some(club_id) = game.manager.team_id.clone().filter(finishes) {
        let before = game.manager.satisfaction;
        game.manager.satisfaction = drifted(before);
        moves.push((
            game.manager.id.clone(),
            club_id,
            before,
            game.manager.satisfaction,
        ));
    }
    let user_id = game.manager.id.clone();
    for manager in game.managers.iter_mut() {
        let Some(club_id) = manager.team_id.clone().filter(finishes) else {
            continue;
        };
        let before = manager.satisfaction;
        manager.satisfaction = drifted(before);
        // The user's copy in `managers` drifts with the user's record; the move is recorded once.
        if manager.id != user_id {
            moves.push((manager.id.clone(), club_id, before, manager.satisfaction));
        }
    }
    for (manager_id, club_id, before, after) in moves {
        if let Some(stint_id) =
            crate::board_state::open_stint_id(&game.board, &manager_id, &club_id)
        {
            crate::board_state::record_pressure(
                game,
                stint_id,
                PressureCause::Drift,
                i32::from(after) - i32::from(before),
                after,
            );
        }
    }
}

/// The distance left to the middle is what is rounded, so two boards the same distance either side
/// of it end the same distance from it (a half rounds away from the middle on both sides).
fn drifted(satisfaction: u8) -> u8 {
    let remaining = (1.0 - ROLLOVER_DRIFT) * (f64::from(satisfaction) - NEUTRAL);
    (NEUTRAL + remaining.round()).clamp(0.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user};
    use domain::manager::Manager;

    fn ai_manager(id: &str, club: Option<&str>, satisfaction: u8) -> Manager {
        let mut manager = Manager::new(
            id.into(),
            "Ai".into(),
            "Manager".into(),
            "1975-01-01".into(),
            "England".into(),
        );
        if let Some(club) = club {
            manager.hire(club.into());
        }
        manager.satisfaction = satisfaction;
        manager
    }

    fn satisfaction_of(game: &Game, id: &str) -> u8 {
        game.managers
            .iter()
            .find(|manager| manager.id == id)
            .unwrap()
            .satisfaction
    }

    fn both_clubs() -> HashSet<String> {
        ["user", "b"].map(str::to_string).into()
    }

    /// Given an AI manager whose club's league is still being played, and one whose season ended
    /// When the boards of the clubs that have finished drift
    /// Then only the second's moves: the first has its turn when its own season ends.
    #[test]
    fn a_board_whose_league_is_still_going_on_does_not_drift_yet() {
        let mut game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("b")], vec![]);
        game.managers.push(ai_manager("playing", Some("held"), 90));
        game.managers.push(ai_manager("finished", Some("b"), 90));

        drift_toward_neutral(&mut game, &both_clubs());

        assert_eq!(satisfaction_of(&game, "playing"), 90);
        assert_eq!(satisfaction_of(&game, "finished"), expected(90.0));
    }

    fn expected(satisfaction: f64) -> u8 {
        (NEUTRAL + ((1.0 - ROLLOVER_DRIFT) * (satisfaction - NEUTRAL)).round()) as u8
    }

    /// Given the user's board at 20 and an AI manager's at 90
    /// When the season rolls over
    /// Then each moves the same share of the way back to 50, the low one up and the high one down
    #[test]
    fn every_board_moves_the_same_share_of_the_way_back_to_the_middle() {
        let mut game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("b")], vec![]);
        game.manager.satisfaction = 20;
        game.managers.push(ai_manager("ai", Some("b"), 90));

        drift_toward_neutral(&mut game, &both_clubs());

        let ai = satisfaction_of(&game, "ai");
        assert_eq!(
            (game.manager.satisfaction, ai),
            (expected(20.0), expected(90.0))
        );
        assert!(game.manager.satisfaction > 20 && ai < 90);
    }

    /// Given the user's board at 20 and an AI manager's at 30, each on an open stint
    /// When the season rolls over
    /// Then each record holds what the drift moved its board by, the user's counted once although
    ///      the user also has a copy in the managers list
    #[test]
    fn the_drift_is_recorded_once_for_each_board() {
        let mut game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("b")], vec![]);
        game.manager.satisfaction = 20;
        game.sync_user_manager_record();
        game.managers.push(ai_manager("ai", Some("b"), 30));
        let user_id = game.manager.id.clone();
        let user_stint = crate::board_state::open_stint(&mut game, &user_id, "user", "2026-07-01");
        let ai_stint = crate::board_state::open_stint(&mut game, "ai", "b", "2026-07-01");

        drift_toward_neutral(&mut game, &both_clubs());

        let drift_of = |id: u64| {
            game.board
                .stints
                .iter()
                .find(|stint| stint.id == id)
                .unwrap()
                .pressure
                .drift
        };
        assert_eq!(drift_of(user_stint), i32::from(expected(20.0)) - 20);
        assert_eq!(drift_of(ai_stint), i32::from(expected(30.0)) - 30);
    }

    /// Given the user's board at 45 and an AI manager's at 55, the same distance either side of
    ///       the middle, where the share moved back lands each on a half point
    /// When the season rolls over
    /// Then both end the same distance from 50
    #[test]
    fn boards_the_same_distance_either_side_of_the_middle_end_the_same_distance_from_it() {
        let mut game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("b")], vec![]);
        game.manager.satisfaction = 45;
        game.managers.push(ai_manager("ai", Some("b"), 55));

        drift_toward_neutral(&mut game, &both_clubs());

        assert_eq!(
            (game.manager.satisfaction, satisfaction_of(&game, "ai")),
            (46, 54)
        );
    }

    /// Given a manager out of work, his last board at 10
    /// When the season rolls over
    /// Then nothing moves: there is no board to drift
    #[test]
    fn a_manager_out_of_work_has_no_board_to_drift() {
        let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![]);
        game.managers.push(ai_manager("free", None, 10));

        drift_toward_neutral(&mut game, &both_clubs());

        assert_eq!(satisfaction_of(&game, "free"), 10);
    }
}
