use super::season_start_string;
use super::tables::{PastTable, positions_by_team};
use crate::game::Game;
use domain::manager::ManagerCareerEntry;
use std::collections::HashMap;

pub(super) fn prepare_seeded_managers(game: &mut Game, first_season: u32) {
    crate::ai_hiring::seed_ai_managers(game);
    let start_date = season_start_string(first_season);

    for manager in game.managers.iter_mut() {
        let Some(team_id) = manager.team_id.clone() else {
            continue;
        };

        if let Some(entry) = manager.current_stint_mut(&team_id) {
            if entry.matches == 0 && entry.wins == 0 && entry.draws == 0 && entry.losses == 0 {
                entry.start_date = start_date.clone();
            }
            manager
                .career_history
                .sort_by(|left, right| left.start_date.cmp(&right.start_date));
            continue;
        }

        let team_name = game
            .teams
            .iter()
            .find(|team| team.id == team_id)
            .map(|team| team.name.clone())
            .unwrap_or_default();
        manager.career_history.push(ManagerCareerEntry {
            team_id,
            team_name,
            start_date: start_date.clone(),
            end_date: None,
            matches: 0,
            wins: 0,
            draws: 0,
            losses: 0,
            best_league_position: None,
            stint_id: None,
        });
        manager
            .career_history
            .sort_by(|left, right| left.start_date.cmp(&right.start_date));
    }
    // The seeded managers' stints opened on today's date, before their spells were backdated.
    crate::board_state::reconcile_open_stints(game);
}

/// Adds each generated season to the record of the manager in charge of each club, through the
/// one routine every season reaches a manager's record by (`manager_records::credit_league_season`),
/// so a generated past and a played season count alike. Every employed manager has an open spell
/// at his club by now (`prepare_seeded_managers`), so the season lands on it.
pub(super) fn upsert_manager_history(game: &mut Game, tables: &[PastTable], season: u32) {
    let standings_by_team = positions_by_team(tables);
    let team_names: HashMap<&str, &str> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team.name.as_str()))
        .collect();
    let on = season_start_string(season);

    for manager in game.managers.iter_mut() {
        let Some(team_id) = manager.team_id.clone() else {
            continue;
        };
        let Some((position, standing)) = standings_by_team.get(team_id.as_str()) else {
            continue;
        };
        let team_name = team_names
            .get(team_id.as_str())
            .copied()
            .unwrap_or_default();
        crate::manager_records::credit_league_season(
            manager,
            &crate::manager_records::LeagueSeason {
                team_id: &team_id,
                team_name,
                won: standing.won,
                drawn: standing.drawn,
                lost: standing.lost,
                position: *position,
                on: &on,
                board_stint: crate::board_state::open_stint_id(&game.board, &manager.id, &team_id),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::history::generate_past_world_history;
    use crate::history::tests::make_game;
    use domain::manager::{Manager, ManagerCareerEntry};

    /// Given the managers of a small world's clubs,
    /// When four past seasons are generated,
    /// Then every club's manager carries that club's titles, matches and best finish.
    #[test]
    fn a_clubs_manager_carries_the_clubs_past() {
        let mut game = make_game();

        generate_past_world_history(&mut game, 2032, 4);

        let mut titles_seen = 0;
        for team in &game.teams {
            let manager = game
                .managers
                .iter()
                .find(|manager| manager.team_id.as_deref() == Some(team.id.as_str()))
                .unwrap_or_else(|| panic!("{} has a manager", team.id));
            let titles = team
                .history
                .iter()
                .filter(|record| record.league_position == 1)
                .count() as u32;
            titles_seen += titles;
            assert_eq!(manager.career_stats.trophies, titles, "{}", team.id);
            assert_eq!(manager.career_stats.matches_managed, 6 * 4);
            let best = team.history.iter().map(|r| r.league_position).min();
            assert_eq!(manager.career_stats.best_finish, best);
        }
        assert_eq!(
            titles_seen, 4,
            "one champion a season in a one-league world"
        );
    }

    /// A manager of `team_id` with no spells on record, the club's manager in `game`.
    fn put_manager_at(game: &mut Game, team_id: &str, spells: Vec<ManagerCareerEntry>) -> String {
        let id = format!("mgr-{team_id}");
        let mut manager = Manager::new(
            id.clone(),
            "Pat".to_string(),
            "Seed".to_string(),
            "1975-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire(team_id.to_string());
        manager.career_history = spells;
        game.managers.push(manager);
        if let Some(team) = game.teams.iter_mut().find(|team| team.id == team_id) {
            team.manager_id = Some(id.clone());
        }
        id
    }

    fn spell(team_id: &str, start: &str, end: Option<&str>, wins: u32) -> ManagerCareerEntry {
        ManagerCareerEntry {
            team_id: team_id.to_string(),
            team_name: String::new(),
            start_date: start.to_string(),
            end_date: end.map(str::to_string),
            matches: wins,
            wins,
            draws: 0,
            losses: 0,
            best_league_position: None,
            stint_id: None,
        }
    }

    fn row(team_id: &str, won: u32, drawn: u32, lost: u32) -> domain::league::StandingEntry {
        let mut row = domain::league::StandingEntry::new(team_id.to_string());
        row.played = won + drawn + lost;
        row.won = won;
        row.drawn = drawn;
        row.lost = lost;
        row
    }

    fn table_of(standings: Vec<domain::league::StandingEntry>) -> super::PastTable {
        super::PastTable {
            competition_id: "league".to_string(),
            standings,
        }
    }

    fn manager<'a>(game: &'a Game, id: &str) -> &'a Manager {
        game.managers
            .iter()
            .find(|manager| manager.id == id)
            .expect("the manager is on record")
    }

    fn open_spell(manager: &Manager) -> &ManagerCareerEntry {
        manager
            .career_history
            .iter()
            .find(|spell| spell.end_date.is_none())
            .expect("an open spell")
    }

    /// Given a club's manager with 20 matches already on his record (8 won, 6 drawn, 6 lost), and a
    ///       past season his club finished with 5 wins, 2 draws and 3 defeats
    /// When the season is added to the managers' records
    /// Then his career totals rise by 10 matches, 5 wins, 2 draws and 3 defeats
    #[test]
    fn a_past_seasons_results_add_to_the_managers_career_totals() {
        let mut game = make_game();
        let id = put_manager_at(&mut game, "team-1", vec![]);
        let totals = |game: &Game| {
            let stats = &manager(game, &id).career_stats;
            (stats.matches_managed, stats.wins, stats.draws, stats.losses)
        };
        {
            let manager = game
                .managers
                .iter_mut()
                .find(|manager| manager.id == id)
                .expect("the manager is on record");
            manager.career_stats.matches_managed = 20;
            manager.career_stats.wins = 8;
            manager.career_stats.draws = 6;
            manager.career_stats.losses = 6;
        }
        let before = totals(&game);

        super::upsert_manager_history(&mut game, &[table_of(vec![row("team-1", 5, 2, 3)])], 2031);

        let after = totals(&game);
        assert_eq!(
            (
                after.0 - before.0,
                after.1 - before.1,
                after.2 - before.2,
                after.3 - before.3
            ),
            (10, 5, 2, 3)
        );
    }

    /// Given a manager back at a club he left before: a closed spell there, then his open one
    /// When a past season of 5 wins, 2 draws and 3 defeats is added
    /// Then it counts on the open spell, and the earlier spell is untouched
    #[test]
    fn a_past_season_counts_on_the_current_spell_not_an_earlier_one_at_the_same_club() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![
                spell("team-1", "2015-07-01", Some("2018-06-30"), 40),
                spell("team-1", "2032-07-01", None, 0),
            ],
        );

        super::upsert_manager_history(&mut game, &[table_of(vec![row("team-1", 5, 2, 3)])], 2031);

        let manager = manager(&game, &id);
        let earlier = &manager.career_history[0];
        let open = open_spell(manager);
        assert_eq!(
            (
                (earlier.matches, earlier.wins),
                (open.matches, open.wins, open.draws, open.losses)
            ),
            ((40, 40), (10, 5, 2, 3))
        );
    }

    /// Given a club's manager who finishes second, then first, then second again
    /// When each season is added in turn
    /// Then first is his best finish, in his career and in his spell: a worse place never replaces it
    #[test]
    fn a_better_finish_becomes_the_best_and_a_worse_one_does_not() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2032-07-01", None, 0)],
        );

        for table in [
            vec![row("team-2", 6, 0, 0), row("team-1", 3, 0, 3)],
            vec![row("team-1", 6, 0, 0), row("team-2", 3, 0, 3)],
            vec![row("team-2", 6, 0, 0), row("team-1", 3, 0, 3)],
        ] {
            super::upsert_manager_history(&mut game, &[table_of(table)], 2031);
        }

        let manager = manager(&game, &id);
        assert_eq!(
            (
                manager.career_stats.best_finish,
                open_spell(manager).best_league_position
            ),
            (Some(1), Some(1))
        );
    }

    /// Given a club's manager whose open spell has no results yet
    /// When the past is prepared from 2028
    /// Then the spell starts on 1 July 2028: his record goes back as far as the history does
    #[test]
    fn an_untouched_open_spell_starts_with_the_first_historical_season() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2032-07-01", None, 0)],
        );

        super::prepare_seeded_managers(&mut game, 2028);

        assert_eq!(open_spell(manager(&game, &id)).start_date, "2028-07-01");
    }

    /// Given clubs whose AI managers are seeded on the world's provisional date, 1 July 2032
    /// When the past is prepared from 2028, which backdates each untouched spell to 1 July 2028
    /// Then each manager's board stint starts when his spell does, and his spell names it
    #[test]
    fn a_seeded_managers_board_stint_starts_with_his_backdated_spell() {
        let mut game = make_game();

        super::prepare_seeded_managers(&mut game, 2028);

        let mut checked = 0;
        for manager in &game.managers {
            let Some(club_id) = manager.team_id.as_deref() else {
                continue;
            };
            let spell = open_spell(manager);
            let stint = game
                .board
                .stints
                .iter()
                .find(|stint| stint.ended_on.is_none() && stint.manager_id == manager.id)
                .expect("a stint for the seeded manager");
            assert_eq!(stint.club_id, club_id);
            assert_eq!(stint.started_on, spell.start_date, "{}", manager.id);
            assert_eq!(spell.stint_id, Some(stint.id), "{}", manager.id);
            checked += 1;
        }
        assert!(checked > 0);
    }

    /// Given a club's manager whose open spell already has results
    /// When the past is prepared from 2028
    /// Then the spell keeps the start date it has
    #[test]
    fn an_open_spell_with_results_keeps_its_own_start_date() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2030-07-01", None, 3)],
        );

        super::prepare_seeded_managers(&mut game, 2028);

        assert_eq!(open_spell(manager(&game, &id)).start_date, "2030-07-01");
    }

    /// Given a manager back at a club he left before: a closed spell there with results, then his
    ///       untouched open one
    /// When the past is prepared from 2028
    /// Then the open spell moves to 2028, the earlier one keeps its dates, and no spell is added
    #[test]
    fn preparing_the_past_moves_only_the_current_spell_at_the_club() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![
                spell("team-1", "2015-07-01", Some("2018-06-30"), 40),
                spell("team-1", "2032-07-01", None, 0),
            ],
        );

        super::prepare_seeded_managers(&mut game, 2028);

        let starts: Vec<&str> = manager(&game, &id)
            .career_history
            .iter()
            .map(|spell| spell.start_date.as_str())
            .collect();
        assert_eq!(starts, vec!["2015-07-01", "2028-07-01"]);
    }

    /// Given the manager of the second club listed, with no spell on record
    /// When the past is prepared from 2028
    /// Then he gets one open spell, from 1 July 2028, named after his own club
    #[test]
    fn a_manager_with_no_spell_gets_one_named_after_his_own_club() {
        let mut game = make_game();
        let id = put_manager_at(&mut game, "team-2", vec![]);

        super::prepare_seeded_managers(&mut game, 2028);

        let spells: Vec<(&str, &str, &str)> = manager(&game, &id)
            .career_history
            .iter()
            .map(|spell| {
                (
                    spell.team_id.as_str(),
                    spell.team_name.as_str(),
                    spell.start_date.as_str(),
                )
            })
            .collect();
        assert_eq!(spells, vec![("team-2", "Club 2", "2028-07-01")]);
    }
}
