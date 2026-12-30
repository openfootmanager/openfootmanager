//! What the season's saved objectives stand for, so a screen that shows them need not work out the
//! board's rules from their rows (#1512).
//!
//! They stay bound to the edition they were set from ([`mandate_in_force`]), while the board's own
//! view moves on to the next phase of a split season. A screen without that view, because the
//! request for it failed, could otherwise show the first phase's points as today's target.
//!
//! [`mandate_in_force`]: crate::board_expectations::mandate_in_force

use serde::Serialize;
use ts_rs::TS;

use crate::board_expectations::stint_current_edition;
use crate::board_objectives::{objectives_league, set_from_a_mandate, users_open_stint};
use crate::game::Game;

/// What the season's saved objectives stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SavedObjectives {
    /// The board has set none.
    None,
    /// Set before the mandates: each is a demand of its own.
    Demands,
    /// A mandate's one target, of the edition the board judges now, or of the last one it judged
    /// when none is left.
    CurrentTarget,
    /// A mandate's one target, of an earlier edition than the board's current one: a split season's
    /// first phase, once it is over.
    EarlierTarget,
}

/// What the user's saved objectives at `team_id` stand for.
pub(crate) fn saved_objectives(game: &Game, team_id: &str) -> SavedObjectives {
    let objectives = &game.board_objectives;
    if objectives.is_empty() {
        return SavedObjectives::None;
    }
    if !set_from_a_mandate(objectives) {
        return SavedObjectives::Demands;
    }
    let current =
        users_open_stint(game, team_id).and_then(|stint| stint_current_edition(game, stint));
    let set_from = objectives_league(game, team_id);
    // With no edition that binds the user there is no other target to take these for.
    let is_current = current.is_none_or(|current| {
        set_from.is_some_and(|league| league.id == current.id && league.season == current.season)
    });
    if is_current {
        SavedObjectives::CurrentTarget
    } else {
        SavedObjectives::EarlierTarget
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{BoardObjective, ObjectiveType};
    use crate::test_support::{club_in_442, game_with_user_at_user};
    use domain::board::{MandateKind, SeasonMandate};
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League};

    /// A two-club edition named `id`, its two matches on `dates`, not played yet.
    fn edition(id: &str, dates: [&str; 2]) -> League {
        let clubs = ["user".to_string(), "rival".to_string()];
        let mut league = League::new(id.to_string(), id.to_string(), 2026, &clubs);
        league.fixtures = dates
            .into_iter()
            .enumerate()
            .map(|(leg, date)| Fixture {
                id: format!("{id}-{leg}"),
                matchday: leg as u32 + 1,
                date: date.to_string(),
                home_team_id: clubs[leg].clone(),
                away_team_id: clubs[1 - leg].clone(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                ..Fixture::default()
            })
            .collect();
        league
    }

    /// The user in charge since before the first of `editions`, each with a mandate, the season's
    /// objectives saved with a points row, as a mandate sets them.
    fn in_charge_through(editions: Vec<League>) -> Game {
        let mut game =
            game_with_user_at_user(vec![club_in_442("user"), club_in_442("rival")], Vec::new());
        game.board.mandates = editions
            .iter()
            .map(|league| SeasonMandate {
                club_id: "user".into(),
                competition_id: league.id.clone(),
                season: league.season,
                kind: MandateKind::FullEdition,
                points_floor: 3,
                requested_points: 3.5,
                games: 2,
                ..SeasonMandate::default()
            })
            .collect();
        game.competitions = editions;
        let user_id = game.manager.id.clone();
        crate::board_state::open_stint(&mut game, &user_id, "user", "2026-01-01");
        game.board_objectives = vec![row(ObjectiveType::LeaguePoints)];
        game
    }

    fn a_split_season() -> Game {
        in_charge_through(vec![
            edition("first-phase", ["2026-02-01", "2026-02-08"]),
            edition("second-phase", ["2026-08-01", "2026-08-08"]),
        ])
    }

    fn row(objective_type: ObjectiveType) -> BoardObjective {
        BoardObjective {
            id: String::new(),
            description: String::new(),
            target: 3,
            objective_type,
            met: false,
        }
    }

    /// Plays `matches` of the edition at `index`.
    fn play(game: &mut Game, index: usize, matches: usize) {
        for fixture in game.competitions[index].fixtures.iter_mut().take(matches) {
            fixture.status = FixtureStatus::Completed;
        }
    }

    /// Given a split season's saved target, set from its first phase
    /// When the first phase is still to begin, and when it is under way
    /// Then the saved target is the current one
    #[test]
    fn a_first_phases_target_is_current_until_that_phase_ends() {
        let mut game = a_split_season();
        assert_eq!(
            saved_objectives(&game, "user"),
            SavedObjectives::CurrentTarget
        );

        play(&mut game, 0, 1);
        assert_eq!(
            saved_objectives(&game, "user"),
            SavedObjectives::CurrentTarget
        );
    }

    /// Given a split season whose first phase, which set the saved target, is over
    /// When the second phase is still to begin, is under way, and is over too
    /// Then the saved target is an earlier one each time: the board's own is the second phase's
    #[test]
    fn a_first_phases_target_is_an_earlier_one_once_that_phase_ends() {
        let mut game = a_split_season();
        play(&mut game, 0, 2);

        for played in 0..=2 {
            play(&mut game, 1, played);
            assert_eq!(
                saved_objectives(&game, "user"),
                SavedObjectives::EarlierTarget,
                "{played} matches into the second phase"
            );
        }
    }

    /// Given a season of one edition that is over while other divisions play on, so the board has
    ///       no target left to show
    /// When the saved target is read
    /// Then it is still the current one, so its count of one of one can be shown
    #[test]
    fn a_finished_editions_target_is_current_with_no_other_after_it() {
        let mut game = in_charge_through(vec![edition("league", ["2026-08-01", "2026-08-08"])]);
        play(&mut game, 0, 2);

        assert_eq!(
            saved_objectives(&game, "user"),
            SavedObjectives::CurrentTarget
        );
    }

    /// Given objectives set before the mandates, with no points row, and then none at all
    /// When they are read beside an edition's mandate
    /// Then the first are demands, each its own, and the second are none
    #[test]
    fn objectives_with_no_points_row_are_demands() {
        let mut game = in_charge_through(vec![edition("league", ["2026-08-01", "2026-08-08"])]);
        game.board_objectives = vec![row(ObjectiveType::LeaguePosition), row(ObjectiveType::Wins)];
        assert_eq!(saved_objectives(&game, "user"), SavedObjectives::Demands);

        game.board_objectives.clear();
        assert_eq!(saved_objectives(&game, "user"), SavedObjectives::None);
    }
}
