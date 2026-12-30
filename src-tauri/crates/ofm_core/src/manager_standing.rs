//! How the board and the fans feel about the user's manager, in the words the Manager tab shows.
//!
//! The screen used to pick the words from the two numbers itself. Its board said "under serious
//! threat" below 30, while the board only warns at 25 (`firing`), so a manager on 27 was told of
//! a threat the board never issues. The board's words now follow its own warning threshold, and
//! the fans' bands live here as the one statement of them.

use domain::manager::Manager;
use serde::Serialize;
use ts_rs::TS;

use crate::board_objectives::{BoardDemands, board_demands};
use crate::firing::{SATISFIED_FROM, STAGE_WARNING, WARN_THRESHOLD, WarningCause};
use crate::game::Game;
use crate::saved_objectives::{SavedObjectives, saved_objectives};

/// The board's view of the manager, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BoardMood {
    VeryPleased,
    Satisfied,
    Concerned,
    /// At or below the board's warning threshold, where the board warns him if it has not yet,
    /// gives a final warning lower down, and sacks a warned manager at the bottom
    /// (`firing::firing_decision`).
    UnderThreat,
}

/// The fans' view of the manager, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum FansMood {
    Adore,
    Behind,
    Mixed,
    Restless,
    Unrest,
}

/// Whether the board has warned its manager, and how far: the warnings still on record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BoardWarning {
    None,
    Warned,
    FinalWarning,
}

/// The board's and the fans' view of a manager, as the Manager tab shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct ManagerStanding {
    pub board: BoardMood,
    pub fans: FansMood,
    /// The board's warning on record: none, a warning, or a final warning.
    pub warning: BoardWarning,
    /// What the board blames now for its fall since it was last satisfied (#1512), by the rule its
    /// warning letters use. It moves with the fall, so it may no longer be what the letter named.
    /// Results when nothing has fallen.
    pub warning_cause: WarningCause,
    /// The board's demands of the season so far, as the board counts them (#1514).
    pub demands: BoardDemands,
    /// What the season's saved objectives stand for, for a screen that shows them.
    pub objectives: SavedObjectives,
}

/// The board's view at `satisfaction`. Under threat exactly where the board warns.
pub fn board_mood(satisfaction: u8) -> BoardMood {
    if satisfaction <= WARN_THRESHOLD {
        BoardMood::UnderThreat
    } else if satisfaction < SATISFIED_FROM {
        BoardMood::Concerned
    } else if satisfaction < 80 {
        BoardMood::Satisfied
    } else {
        BoardMood::VeryPleased
    }
}

/// The fans' view at `fan_approval`.
pub fn fans_mood(fan_approval: u8) -> FansMood {
    match fan_approval {
        80.. => FansMood::Adore,
        60..=79 => FansMood::Behind,
        40..=59 => FansMood::Mixed,
        20..=39 => FansMood::Restless,
        _ => FansMood::Unrest,
    }
}

/// The board's warning at `warning_stage`, as `firing` records it.
pub fn board_warning(warning_stage: u8) -> BoardWarning {
    match warning_stage {
        0 => BoardWarning::None,
        STAGE_WARNING => BoardWarning::Warned,
        _ => BoardWarning::FinalWarning,
    }
}

/// The standing of `manager`, with the board's demands counted, what the board blames now and what
/// the saved objectives stand for.
fn manager_standing(
    manager: &Manager,
    demands: BoardDemands,
    warning_cause: WarningCause,
    objectives: SavedObjectives,
) -> ManagerStanding {
    ManagerStanding {
        board: board_mood(manager.satisfaction),
        fans: fans_mood(manager.fan_approval),
        warning: board_warning(manager.warning_stage),
        warning_cause,
        demands,
        objectives,
    }
}

/// The user's standing, with what the board blames now read from the user's open stint.
pub fn users_standing(game: &Game) -> ManagerStanding {
    let team_id = game.manager.team_id.as_deref().unwrap_or_default();
    manager_standing(
        &game.manager,
        board_demands(game, team_id),
        crate::firing::users_warning_cause(game, team_id),
        saved_objectives(game, team_id),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firing::STAGE_FINAL;
    use crate::game::{BoardObjective, ObjectiveType};

    /// The user's club in a mandate season under way, none of its rows met yet, with a wage
    /// budget `headroom` above its wage bill (below it when negative).
    fn a_mandate_season_with_wage_headroom(headroom: i64) -> Game {
        let mut game = crate::test_support::game_with_user_at_user(
            vec![crate::test_support::club_in_442("user")],
            Vec::new(),
        );
        let row = |id: &str, objective_type: ObjectiveType, target: u32| BoardObjective {
            id: id.into(),
            description: String::new(),
            target,
            objective_type,
            met: false,
        };
        game.board_objectives = vec![
            row("obj_position", ObjectiveType::LeaguePosition, 5),
            row("obj_points", ObjectiveType::LeaguePoints, 52),
            row("obj_finance", ObjectiveType::FinancialStability, 100),
        ];
        let bill = crate::finances::calc_wages(&game, "user");
        game.teams
            .iter_mut()
            .find(|team| team.id == "user")
            .expect("the user's club")
            .wage_budget = bill + headroom;
        game
    }

    /// Given the user's mandate season under way, its wage-budget row not met before the league
    ///       is complete, and the club's wages within budget
    /// When the user's standing is read
    /// Then the wage budget reads kept, from the club's finances today
    #[test]
    fn the_users_standing_reads_the_wage_budget_from_todays_finances() {
        let standing = users_standing(&a_mandate_season_with_wage_headroom(0));

        assert_eq!(standing.demands.wage_budget_kept, Some(true));
    }

    /// Given the user's mandate season under way and a wage budget one under the club's wage bill
    /// When the user's standing is read
    /// Then the wage budget reads overspent
    #[test]
    fn the_users_standing_reads_a_wage_bill_over_budget_as_overspent() {
        let standing = users_standing(&a_mandate_season_with_wage_headroom(-1));

        assert_eq!(standing.demands.wage_budget_kept, Some(false));
    }

    /// Given the board's satisfaction just above and at its warning threshold (25)
    /// When its mood is read
    /// Then 27 and 26 are concerned, and 25 is under threat, where the board warns (the screen
    ///      called 27 a threat)
    #[test]
    fn the_board_is_under_threat_exactly_where_it_warns() {
        assert_eq!(board_mood(27), BoardMood::Concerned);
        assert_eq!(board_mood(26), BoardMood::Concerned);
        assert_eq!(board_mood(25), BoardMood::UnderThreat);
        assert_eq!(board_mood(0), BoardMood::UnderThreat);
    }

    /// Given the board's satisfaction at each band edge above the threat
    /// When its mood is read
    /// Then 49 is concerned, 50 and 79 satisfied, 80 very pleased
    #[test]
    fn the_boards_other_bands_start_at_fifty_and_eighty() {
        assert_eq!(board_mood(49), BoardMood::Concerned);
        assert_eq!(board_mood(50), BoardMood::Satisfied);
        assert_eq!(board_mood(79), BoardMood::Satisfied);
        assert_eq!(board_mood(80), BoardMood::VeryPleased);
    }

    /// Given the fans' approval at each band edge
    /// When their mood is read
    /// Then the bands start at 80, 60, 40 and 20, as the screen showed them
    #[test]
    fn the_fans_bands_start_at_eighty_sixty_forty_and_twenty() {
        let read: Vec<FansMood> = [80, 79, 60, 59, 40, 39, 20, 19]
            .into_iter()
            .map(fans_mood)
            .collect();
        assert_eq!(
            read,
            vec![
                FansMood::Adore,
                FansMood::Behind,
                FansMood::Behind,
                FansMood::Mixed,
                FansMood::Mixed,
                FansMood::Restless,
                FansMood::Restless,
                FansMood::Unrest,
            ]
        );
    }

    /// Given a manager's standing
    /// When it goes over the wire
    /// Then both moods, the warning and what the objectives stand for are snake_case words
    #[test]
    fn a_standing_serializes_as_two_words() {
        let mut manager = Manager::new(
            "m".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "GB".into(),
        );
        manager.satisfaction = 20;
        manager.fan_approval = 85;
        manager.warning_stage = STAGE_FINAL;

        assert_eq!(
            serde_json::to_value(manager_standing(
                &manager,
                BoardDemands::default(),
                WarningCause::Both,
                SavedObjectives::CurrentTarget,
            ))
            .unwrap(),
            serde_json::json!({
                "board": "under_threat",
                "fans": "adore",
                "warning": "final_warning",
                "warning_cause": "both",
                "demands": { "met": 0, "total": 0, "wage_budget_kept": null },
                "objectives": "current_target"
            })
        );
    }

    /// The user warned once, on an open stint whose board has fallen by `results` and `finance`
    /// since it was last satisfied, with no mandate in sight.
    fn a_warned_user_after(results: i32, finance: i32) -> Game {
        let mut game = crate::test_support::game_with_user_at_user(
            vec![crate::test_support::club_in_442("user")],
            Vec::new(),
        );
        game.manager.warning_stage = STAGE_WARNING;
        let user_id = game.manager.id.clone();
        let stint_id = crate::board_state::open_stint(&mut game, &user_id, "user", "2026-07-01");
        game.board
            .stints
            .iter_mut()
            .find(|stint| stint.id == stint_id)
            .expect("the stint just opened")
            .pressure = domain::board::BoardPressure {
            results,
            finance,
            review: 0,
            drift: 0,
        };
        game
    }

    /// Given the user warned, with a fall of 4 from results and 20 from finances since the board
    ///       was last satisfied, and no mandate in sight
    /// When the user's standing is read
    /// Then it blames the finances: the dashboard names the cause even when there is no target to
    ///      show
    #[test]
    fn the_users_standing_blames_the_larger_fall() {
        let standing = users_standing(&a_warned_user_after(-4, -20));

        assert_eq!(standing.warning, BoardWarning::Warned);
        assert_eq!(standing.warning_cause, WarningCause::Finances);
    }

    /// Given a user warned at a fall of 17 from results and 8 from finances, which the letter
    ///       blamed on results, whose finances have since cost 4 more
    /// When the user's standing is read before and after
    /// Then the warning is the same one while the cause has moved from results to both: the cause
    ///      is what concerns the board now, not what the letter said
    #[test]
    fn the_cause_moves_while_the_warning_stands() {
        let at_the_letter = users_standing(&a_warned_user_after(-17, -8));
        let now = users_standing(&a_warned_user_after(-17, -12));

        assert_eq!(at_the_letter.warning, BoardWarning::Warned);
        assert_eq!(at_the_letter.warning_cause, WarningCause::Results);
        assert_eq!(now.warning, BoardWarning::Warned);
        assert_eq!(now.warning_cause, WarningCause::Both);
    }

    /// Given the board's warning stage as `firing` records it: none, a warning, a final warning
    /// When the standing reads it
    /// Then it says none, warned and final warning, so the tab can tell a manager where he stands
    #[test]
    fn a_standing_carries_the_boards_warning() {
        let read: Vec<BoardWarning> = [0, STAGE_WARNING, STAGE_FINAL]
            .into_iter()
            .map(board_warning)
            .collect();
        assert_eq!(
            read,
            vec![
                BoardWarning::None,
                BoardWarning::Warned,
                BoardWarning::FinalWarning
            ]
        );
    }
}
