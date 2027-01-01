//! A career that opens in Brazil sets the clock back to December, and one in Argentina to January,
//! in the middle of Europe's season before the world was built: its leagues are open again, so
//! nobody there has finished it.

use crate::game::Game;
use crate::slices::teams::league_member_ids;
use crate::world::ladder::is_ladder_table;
use std::collections::HashMap;

/// Drops what the world remembers of any season its leagues have still to finish: the clubs'
/// records and the awards, which its real end would add a second time, and the players' seasons,
/// because the past must not show a season that isn't over.
///
/// Run once the competitions have been rebuilt for the new date, and before the board sets its
/// mandates, which read the clubs' records. A career an author wrote stays whole. It gets no second
/// row either: a season's end writes every player's under the season of the manager's own league.
pub(crate) fn forget_seasons_still_open(game: &mut Game) {
    let mut first_open_season: HashMap<String, u32> = HashMap::new();
    for league in game.competitions.iter().filter(|c| is_ladder_table(c)) {
        for club in league_member_ids(league) {
            first_open_season
                .entry(club.to_string())
                .and_modify(|season| *season = league.season.min(*season))
                .or_insert(league.season);
        }
    }
    let is_open = |club: &str, season: u32| {
        first_open_season
            .get(club)
            .is_some_and(|first| season >= *first)
    };

    super::rivalries::forget_open_finishes(game, is_open);
    for team in &mut game.teams {
        let club = team.id.as_str();
        team.history.retain(|record| !is_open(club, record.season));
    }
    // A world that was given no past owes its managers none, and gave no player a season either.
    if let Some(first_season) = game.world_history.managers_owed_from {
        let authored = &game.world_history.players_with_an_authored_career;
        for player in &mut game.players {
            if authored.contains(&player.id) {
                continue;
            }
            player.career.retain(|entry| {
                entry.season < first_season || !is_open(&entry.team_id, entry.season)
            });
        }
    }

    // Both halves share one set of player rows, even after the first half has rolled over.
    let mut season_of_league = HashMap::new();
    for league in game.competitions.iter().filter(|c| is_ladder_table(c)) {
        let first = league_member_ids(league)
            .into_iter()
            .filter_map(|club| first_open_season.get(club).copied())
            .min()
            .unwrap_or(league.season);
        season_of_league.insert(league.id.as_str(), first);
    }
    let first_open_anywhere = season_of_league.values().min().copied();
    game.world_history.season_awards.retain(|record| {
        let first_open = match &record.competition_id {
            Some(league) => season_of_league.get(league.as_str()).copied(),
            None => first_open_anywhere,
        };
        first_open.is_none_or(|first| record.season < first)
    });
}

#[cfg(test)]
mod tests {
    use super::forget_seasons_still_open;
    use crate::game::Game;
    use crate::history::generate_past_tables;
    use crate::history::tests::make_game;
    use domain::league::League;
    use domain::player::CareerEntry;
    use domain::world_history::HistoricalSeasonAwardsRecord;

    /// Two leagues of two clubs with the seasons of 2029 to 2031 behind them, and the first league
    /// set back into its season of 2031.
    fn first_league_back_in_2031() -> Game {
        with_a_past(make_game(), 3)
    }

    fn awards_of(league: Option<&str>, season: u32) -> HistoricalSeasonAwardsRecord {
        HistoricalSeasonAwardsRecord {
            season,
            competition_id: league.map(str::to_string),
            golden_boot: None,
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: None,
        }
    }

    /// [`first_league_back_in_2031`] for a given world and number of past seasons, each with a row for
    /// every player who came without a career and with the awards of both leagues.
    fn with_a_past(mut game: Game, seasons: u32) -> Game {
        let league = |id: &str, clubs: [&str; 2]| {
            League::new(id.into(), id.into(), 2032, &clubs.map(String::from))
        };
        game.competitions = vec![
            league("reopened", ["team-1", "team-2"]),
            league("over", ["team-3", "team-4"]),
        ];
        generate_past_tables(&mut game, 2032, seasons);
        for season in 2032 - seasons..2032 {
            for league in ["reopened", "over"] {
                let awards = awards_of(Some(league), season);
                game.world_history.record_season_awards(awards);
            }
            let authored = &game.world_history.players_with_an_authored_career;
            for player in &mut game.players {
                if !authored.contains(&player.id) {
                    player.career.push(CareerEntry {
                        season,
                        team_id: player.team_id.clone().expect("a club"),
                        ..Default::default()
                    });
                }
            }
        }
        game.competitions[0].season = 2031;
        game
    }

    /// Given the first half has moved to 2032 while the second still plays 2031,
    /// when the clubs lose their 2031 rows, then the first half loses only its 2031 awards.
    #[test]
    fn the_first_half_loses_its_awards_when_the_second_half_reopens() {
        let mut game = first_league_back_in_2031();
        let mut opening = game.competitions[0].clone();
        opening.id = "opening".into();
        opening.season = 2032;
        game.competitions.push(opening);
        game.world_history
            .record_season_awards(awards_of(Some("opening"), 2030));
        game.world_history
            .record_season_awards(awards_of(Some("opening"), 2031));

        forget_seasons_still_open(&mut game);

        let kept = &game.world_history.season_awards;
        assert!(!kept.contains(&awards_of(Some("opening"), 2031)));
        assert!(kept.contains(&awards_of(Some("opening"), 2030)));
        assert!(kept.contains(&awards_of(Some("over"), 2031)));
    }

    /// Given two leagues and one year of history, when one reopens after a save,
    /// then only the finished league's top two are still rivals.
    #[test]
    fn reopening_a_league_undoes_the_rivalry_it_started() {
        let mut game = with_a_past(make_game(), 1);
        assert_eq!(game.world_history.rivalries.len(), 2);
        let saved = serde_json::to_string(&game.world_history).unwrap();
        game.world_history = serde_json::from_str(&saved).unwrap();

        forget_seasons_still_open(&mut game);

        assert_eq!(game.world_history.rivalries.len(), 1);
        assert_eq!(game.world_history.rivalries[0].team_a_id, "team-3");
    }

    /// Given an author named one pair of rivals in 2031, when both leagues reopen,
    /// then that pair stays exactly as written and the generated pair goes.
    #[test]
    fn reopening_leaves_an_authored_rivalry_of_the_same_year_alone() {
        let mut game = make_game();
        game.world_history
            .upsert_rivalry("team-2", "team-1", 89, Some(2031));
        let authored = game.world_history.rivalries.clone();
        let mut game = with_a_past(game, 1);
        assert_eq!(game.world_history.rivalries.len(), 2);
        game.competitions[1].season = 2031;

        forget_seasons_still_open(&mut game);

        assert_eq!(game.world_history.rivalries, authored);
    }

    /// Given a league set back into its season of 2031, and another whose next is 2032
    /// When the open seasons are forgotten
    /// Then the first league's clubs have no record of 2031, and the other's keep theirs
    #[test]
    fn a_club_has_no_record_of_a_season_its_league_is_still_playing() {
        let mut game = first_league_back_in_2031();

        forget_seasons_still_open(&mut game);

        let last_seasons: Vec<Option<u32>> = game
            .teams
            .iter()
            .map(|team| team.history.last().map(|record| record.season))
            .collect();
        assert_eq!(
            last_seasons,
            vec![Some(2030), Some(2030), Some(2031), Some(2031)]
        );
    }

    /// Given the same world
    /// When the open seasons are forgotten
    /// Then the seasons we gave the first league's players end in 2030, and the others' in 2031
    #[test]
    fn a_player_has_no_season_his_league_is_still_playing() {
        let mut game = first_league_back_in_2031();

        forget_seasons_still_open(&mut game);

        for player in &game.players {
            let club = player.team_id.as_deref().expect("a club");
            let expected = if matches!(club, "team-1" | "team-2") {
                2030
            } else {
                2031
            };
            let last = player.career.last().map(|entry| entry.season);
            assert_eq!(last, Some(expected), "{} at {club}", player.id);
        }
    }

    /// A season of 2031 an author wrote.
    fn authored_season() -> Vec<CareerEntry> {
        vec![CareerEntry {
            season: 2031,
            team_id: "team-1".to_string(),
            appearances: 20,
            minutes: Some(1800),
            ..Default::default()
        }]
    }

    /// Given the same world, and a player of the first league who came with a season of 2031
    /// When the open seasons are forgotten
    /// Then he keeps it
    #[test]
    fn an_authored_player_season_is_kept() {
        let mut game = make_game();
        game.players[0].career = authored_season();
        let mut game = with_a_past(game, 3);

        forget_seasons_still_open(&mut game);

        assert_eq!(game.players[0].career, authored_season());
    }

    /// Given the same player in a world that is given no past
    /// When the open seasons are forgotten
    /// Then he keeps it
    #[test]
    fn an_authored_player_season_is_kept_in_a_world_without_a_past() {
        let mut game = make_game();
        game.players[0].career = authored_season();
        let mut game = with_a_past(game, 0);

        forget_seasons_still_open(&mut game);

        assert_eq!(game.players[0].career, authored_season());
    }

    /// Given the same world, and awards an author gave across all its leagues in 2031 and in 2030
    /// When the open seasons are forgotten
    /// Then the first league's awards of 2031 and the world's are gone, and the others stay
    #[test]
    fn a_season_still_being_played_has_no_awards() {
        let mut game = first_league_back_in_2031();
        for season in [2030, 2031] {
            let awards = awards_of(None, season);
            game.world_history.record_season_awards(awards);
        }

        forget_seasons_still_open(&mut game);

        let kept: Vec<(u32, Option<&str>)> = game
            .world_history
            .season_awards
            .iter()
            .map(|record| (record.season, record.competition_id.as_deref()))
            .collect();
        assert_eq!(
            kept,
            vec![
                (2031, Some("over")),
                (2030, None),
                (2030, Some("over")),
                (2030, Some("reopened")),
                (2029, Some("over")),
                (2029, Some("reopened")),
            ]
        );
    }
}
