//! What a generated past is worth to the managers of the clubs that lived it. They are given it when
//! a career begins, not when the world is built: until then a manager's rating is his own, so the
//! matches a career missed are played the same with a past and without one.

use super::season_start_string;
use crate::game::Game;
use crate::manager_records::{LeagueSeason, credit_league_season};
use domain::manager::Manager;
use domain::team::{Team, TeamSeasonRecord};
use std::collections::{BTreeSet, HashMap};

/// Whether `season` counts on the record of `manager`, at his club today. An author who gave him
/// matches has written his record, and one who dated his spell has said which seasons it holds. The
/// managers in `seated_by_the_world` are its own: it gave them their clubs with the past behind them.
pub(super) fn answers_for_past_season(
    manager: &Manager,
    season: u32,
    seated_by_the_world: &BTreeSet<String>,
) -> bool {
    let has_a_record = manager.career_stats.matches_managed > 0
        || manager.career_history.iter().any(|spell| spell.matches > 0);
    if has_a_record {
        return false;
    }
    let spell = manager
        .team_id
        .as_deref()
        .and_then(|club| manager.current_stint(club));
    spell.is_none_or(|spell| {
        seated_by_the_world.contains(&manager.id) || spell.start_date <= season_start_string(season)
    })
}

/// Adds the seasons the world was built with to the record of each club's manager, but for the
/// user's, and dates his spell and his board stint from the first of them.
///
/// Run as a career begins, once its missed days are over and before the player takes a club, so the
/// manager who makes way keeps his record. It happens once: the world remembers what it still owes
/// (`managers_owed_from`), and a save from before that owes nothing.
pub(crate) fn credit_managers_with_the_past(game: &mut Game) {
    let seated = std::mem::take(&mut game.world_history.managers_seated_by_the_world);
    game.world_history.players_with_an_authored_career.clear();
    game.world_history.generated_rivalry_finishes.clear();
    let Some(first_season) = game.world_history.managers_owed_from.take() else {
        return;
    };
    let Game {
        managers,
        teams,
        board,
        manager_id: users_manager_id,
        ..
    } = game;
    let clubs: HashMap<&str, &Team> = teams.iter().map(|team| (team.id.as_str(), team)).collect();

    for manager in managers
        .iter_mut()
        .filter(|manager| manager.id != *users_manager_id)
    {
        let Some(club) = manager
            .team_id
            .as_deref()
            .and_then(|club| clubs.get(club).copied())
        else {
            continue;
        };
        let seasons: Vec<&TeamSeasonRecord> = club
            .history
            .iter()
            .filter(|record| {
                record.season >= first_season
                    && answers_for_past_season(manager, record.season, &seated)
            })
            .collect();
        let Some(first) = seasons.iter().map(|record| record.season).min() else {
            continue;
        };
        let since = season_start_string(first);
        if let Some(spell) = manager.current_stint_mut(&club.id)
            && spell.start_date > since
        {
            spell.start_date = since.clone();
        }
        let board_stint = crate::board_state::open_stint_id(board, &manager.id, &club.id);
        for record in seasons {
            credit_league_season(
                manager,
                &LeagueSeason {
                    team_id: &club.id,
                    team_name: &club.name,
                    won: record.won,
                    drawn: record.drawn,
                    lost: record.lost,
                    position: record.league_position,
                    on: &since,
                    board_stint,
                },
            );
        }
        manager
            .career_history
            .sort_by(|left, right| left.start_date.cmp(&right.start_date));
    }

    // The boards counted these managers as appointed today.
    crate::board_state::reconcile_open_stints(game);
    crate::board_expectations::reissue_contracts(game);
}

#[cfg(test)]
mod tests {
    use super::credit_managers_with_the_past;
    use crate::game::Game;
    use crate::history::generate_past_tables;
    use crate::history::tests::make_game;
    use domain::manager::{Manager, ManagerCareerEntry};
    use domain::team::TeamSeasonRecord;

    /// Given a small world with a manager at every club, and four past seasons
    /// When a career begins and the managers are given them
    /// Then every club's manager carries that club's titles, matches and best finish
    #[test]
    fn a_clubs_manager_carries_the_clubs_past() {
        let mut game = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut game);
        generate_past_tables(&mut game, 2032, 4);

        credit_managers_with_the_past(&mut game);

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

    /// Given a small world with a manager at every club
    /// When four past seasons are generated, and no career has begun
    /// Then no manager has a match on record: his rating would move the matches a career missed
    #[test]
    fn managers_have_no_past_until_a_career_begins() {
        let mut game = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut game);

        generate_past_tables(&mut game, 2032, 4);

        assert!(
            game.managers
                .iter()
                .all(|manager| manager.career_stats.matches_managed == 0)
        );
    }

    /// A manager of `team_id` with these spells on record, the club's manager in `game`.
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

    /// The same, for a manager the world gave the club when it was built.
    fn seat_manager_at(game: &mut Game, team_id: &str, spells: Vec<ManagerCareerEntry>) -> String {
        let id = put_manager_at(game, team_id, spells);
        let seated = &mut game.world_history.managers_seated_by_the_world;
        seated.insert(id.clone());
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

    /// Gives `team_id` a past of one season for each of `places`, the last in 2031, each of 5 wins,
    /// 2 draws and 3 defeats, which its manager is still owed.
    fn owe_a_past(game: &mut Game, team_id: &str, places: &[u32]) {
        let first = 2032 - places.len() as u32;
        let team = game
            .teams
            .iter_mut()
            .find(|team| team.id == team_id)
            .expect("the club");
        team.history = (first..)
            .zip(places)
            .map(|(season, place)| TeamSeasonRecord {
                season,
                league_position: *place,
                played: 10,
                won: 5,
                drawn: 2,
                lost: 3,
                goals_for: 0,
                goals_against: 0,
                competition_id: "league".to_string(),
            })
            .collect();
        game.world_history.managers_owed_from = Some(first);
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

    /// Given a club's manager seated today, and the last three seasons of his club
    /// When a career begins and he is given them, and then again
    /// Then he has the 30 matches once: 15 wins, 6 draws and 9 defeats
    #[test]
    fn a_manager_is_given_his_clubs_past_once() {
        let mut game = make_game();
        let id = seat_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2032-07-01", None, 0)],
        );
        owe_a_past(&mut game, "team-1", &[4, 4, 4]);

        credit_managers_with_the_past(&mut game);
        credit_managers_with_the_past(&mut game);

        let stats = &manager(&game, &id).career_stats;
        assert_eq!(
            (stats.matches_managed, stats.wins, stats.draws, stats.losses),
            (30, 15, 6, 9)
        );
    }

    /// Given a manager a world file gives 40 matches on an earlier spell, and three past seasons of
    ///       the club he is at now
    /// When a career begins
    /// Then his record is as the file has it
    #[test]
    fn a_manager_with_matches_on_record_is_given_nothing() {
        let mut game = make_game();
        let spells = vec![
            spell("team-1", "2015-07-01", Some("2018-06-30"), 40),
            spell("team-1", "2032-07-01", None, 0),
        ];
        let id = seat_manager_at(&mut game, "team-1", spells);
        owe_a_past(&mut game, "team-1", &[1, 1, 1]);

        credit_managers_with_the_past(&mut game);

        let manager = manager(&game, &id);
        let spells: Vec<(&str, u32)> = manager
            .career_history
            .iter()
            .map(|spell| (spell.start_date.as_str(), spell.matches))
            .collect();
        assert_eq!(spells, vec![("2015-07-01", 40), ("2032-07-01", 0)]);
        assert_eq!(manager.career_stats.trophies, 0);
    }

    /// Given a manager a world file puts at his club from 1 July 2030, with no matches on record
    /// When a career begins in 2032 with the club's seasons from 2029
    /// Then he is given those of 2030 and 2031 alone, and his spell keeps its start
    #[test]
    fn an_authored_spell_holds_only_the_seasons_since_it_began() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2030-07-01", None, 0)],
        );
        owe_a_past(&mut game, "team-1", &[1, 2, 2]);

        credit_managers_with_the_past(&mut game);

        let manager = manager(&game, &id);
        let spell = open_spell(manager);
        assert_eq!(
            (spell.start_date.as_str(), spell.matches),
            ("2030-07-01", 20)
        );
        assert_eq!(manager.career_stats.trophies, 0);
    }

    /// Given a career that begins on 1 July 2032, and a manager a world file puts at his club from
    ///       that very day, with no matches on record
    /// When he is given the club's last three seasons
    /// Then none of them is his, and his spell keeps its start
    #[test]
    fn an_authored_spell_from_the_opening_day_holds_no_past_season() {
        let mut game = make_game();
        let id = put_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2032-07-01", None, 0)],
        );
        owe_a_past(&mut game, "team-1", &[1, 1, 1]);

        credit_managers_with_the_past(&mut game);

        let manager = manager(&game, &id);
        let spell = open_spell(manager);
        assert_eq!(
            (spell.start_date.as_str(), spell.matches),
            ("2032-07-01", 0)
        );
        assert_eq!(manager.career_stats.trophies, 0);
    }

    /// Given a world with no past to give, which remembers the managers it seated and a player whose
    ///       career an author wrote
    /// When a career begins
    /// Then it no longer does: from now on they are managers and players like any other
    #[test]
    fn a_career_forgets_who_came_with_the_world() {
        let mut game = make_game();
        game.world_history
            .players_with_an_authored_career
            .insert("player-1".to_string());
        crate::ai_hiring::fill_vacant_clubs(&mut game);
        assert_eq!(game.world_history.managers_seated_by_the_world.len(), 4);

        credit_managers_with_the_past(&mut game);

        assert!(game.world_history.managers_seated_by_the_world.is_empty());
        assert!(
            game.world_history
                .players_with_an_authored_career
                .is_empty()
        );
    }

    /// Given a manager back at a club he left before: a closed spell there with no matches, then his
    ///       open one
    /// When a past season of 5 wins, 2 draws and 3 defeats is added
    /// Then it counts on the open spell, and the earlier spell is untouched
    #[test]
    fn a_past_season_counts_on_the_current_spell_not_an_earlier_one_at_the_same_club() {
        let mut game = make_game();
        let id = seat_manager_at(
            &mut game,
            "team-1",
            vec![
                spell("team-1", "2015-07-01", Some("2018-06-30"), 0),
                spell("team-1", "2032-07-01", None, 0),
            ],
        );
        owe_a_past(&mut game, "team-1", &[4]);

        credit_managers_with_the_past(&mut game);

        let spells: Vec<(&str, u32)> = manager(&game, &id)
            .career_history
            .iter()
            .map(|spell| (spell.start_date.as_str(), spell.matches))
            .collect();
        assert_eq!(spells, vec![("2015-07-01", 0), ("2031-07-01", 10)]);
    }

    /// Given a club that finished second, then first, then second again
    /// When its manager is given those seasons
    /// Then first is his best finish, in his career and in his spell: a worse place never replaces it
    #[test]
    fn a_better_finish_becomes_the_best_and_a_worse_one_does_not() {
        let mut game = make_game();
        let id = seat_manager_at(
            &mut game,
            "team-1",
            vec![spell("team-1", "2032-07-01", None, 0)],
        );
        owe_a_past(&mut game, "team-1", &[2, 1, 2]);

        credit_managers_with_the_past(&mut game);

        let manager = manager(&game, &id);
        assert_eq!(
            (
                manager.career_stats.best_finish,
                open_spell(manager).best_league_position
            ),
            (Some(1), Some(1))
        );
    }

    /// Given clubs whose managers the world seated on 1 July 2032, and seasons from 2028
    /// When a career begins
    /// Then each manager's spell and board stint start on 1 July 2028, and his spell names the stint
    #[test]
    fn a_seated_managers_spell_and_stint_start_with_the_past() {
        let mut game = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut game);
        generate_past_tables(&mut game, 2032, 4);

        credit_managers_with_the_past(&mut game);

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
                .expect("a stint for the seated manager");
            assert_eq!(stint.club_id, club_id);
            assert_eq!(spell.start_date, "2028-07-01", "{}", manager.id);
            assert_eq!(stint.started_on, "2028-07-01", "{}", manager.id);
            assert_eq!(spell.stint_id, Some(stint.id), "{}", manager.id);
            checked += 1;
        }
        assert_eq!(checked, 4);
    }

    /// Given the manager of the second club listed, with no spell on record
    /// When he is given four seasons, from 2028
    /// Then he has one open spell, from 1 July 2028, named after his own club
    #[test]
    fn a_manager_with_no_spell_gets_one_named_after_his_own_club() {
        let mut game = make_game();
        let id = put_manager_at(&mut game, "team-2", vec![]);
        owe_a_past(&mut game, "team-2", &[3, 3, 3, 3]);

        credit_managers_with_the_past(&mut game);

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
