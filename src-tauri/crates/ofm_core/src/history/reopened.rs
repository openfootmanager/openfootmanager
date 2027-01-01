//! A career that opens in Brazil sets the clock back to December, in the middle of the season the
//! world was built after: that season's leagues are open again, so nobody has finished it.

use crate::game::Game;
use crate::slices::teams::league_member_ids;
use crate::world::ladder::is_ladder_table;
use std::collections::HashMap;

/// Drops what the world remembers of any season its leagues have still to finish: the clubs'
/// records and the awards, which its real end would add a second time, and the generated player
/// seasons, because the past must not show a season that isn't over.
///
/// Run once the competitions have been rebuilt for the new date, and before the board sets its
/// mandates, which read the clubs' records. A career an author wrote stays whole. It gets no second
/// row either: a season's end writes every player's under the season of the manager's own league.
pub(crate) fn forget_seasons_still_open(game: &mut Game) {
    let mut first_open_season: HashMap<String, u32> = HashMap::new();
    let mut season_of_league: HashMap<String, u32> = HashMap::new();
    for league in game.competitions.iter().filter(|c| is_ladder_table(c)) {
        season_of_league.insert(league.id.clone(), league.season);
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

    for team in &mut game.teams {
        let club = team.id.as_str();
        team.history.retain(|record| !is_open(club, record.season));
    }
    // A world with no generated past owes its managers none, and has no generated career either.
    if let Some(first_generated) = game.world_history.managers_owed_from {
        let authored = &game.world_history.players_with_an_authored_career;
        for player in &mut game.players {
            if authored.contains(&player.id) {
                continue;
            }
            player.career.retain(|entry| {
                entry.season < first_generated || !is_open(&entry.team_id, entry.season)
            });
        }
    }

    // An award across the whole world is not decided while any league of its season is open.
    let first_open_anywhere = season_of_league.values().min().copied();
    game.world_history.season_awards.retain(|record| {
        let first_open = match &record.competition_id {
            Some(league) => season_of_league.get(league).copied(),
            None => first_open_anywhere,
        };
        first_open.is_none_or(|first| record.season < first)
    });
}

#[cfg(test)]
mod tests {
    use super::forget_seasons_still_open;
    use crate::game::Game;
    use crate::history::generate_past_world_history;
    use crate::history::tests::make_game;
    use domain::league::League;
    use domain::player::CareerEntry;

    /// Two leagues of two clubs with the seasons of 2029 to 2031 behind them, and the first league
    /// set back into its season of 2031.
    fn first_league_back_in_2031() -> Game {
        with_a_past(make_game(), 3)
    }

    /// [`first_league_back_in_2031`] for a given world and number of past seasons.
    fn with_a_past(mut game: Game, seasons: u32) -> Game {
        let league = |id: &str, clubs: [&str; 2]| {
            League::new(id.into(), id.into(), 2032, &clubs.map(String::from))
        };
        game.competitions = vec![
            league("reopened", ["team-1", "team-2"]),
            league("over", ["team-3", "team-4"]),
        ];
        generate_past_world_history(&mut game, 2032, seasons);
        game.competitions[0].season = 2031;
        game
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
    /// Then the generated careers of the first league's players end in 2030, and the others' in 2031
    #[test]
    fn a_player_has_no_generated_season_his_league_is_still_playing() {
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

    /// A season of 2031 an author wrote that looks like a generated one: 90 minutes a match and no
    /// rating at the end.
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

    /// Given the same world, whose awards are across all its leagues
    /// When the open seasons are forgotten
    /// Then the awards of 2031 are gone and those of 2030 and 2029 stay
    #[test]
    fn a_season_still_being_played_has_no_awards() {
        let mut game = first_league_back_in_2031();

        forget_seasons_still_open(&mut game);

        let seasons: Vec<u32> = game
            .world_history
            .season_awards
            .iter()
            .map(|record| record.season)
            .collect();
        assert_eq!(seasons, vec![2030, 2029]);
    }
}
