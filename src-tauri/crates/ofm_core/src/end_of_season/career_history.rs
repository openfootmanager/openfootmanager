//! The career row a season leaves on each player who played in it.

use super::{rollover_division, world_year::career_rows_began_on};
use crate::game::Game;
use domain::player::Player;
use domain::team::Team;

/// Each player with appearances gets career entries for the season: one per club he played for,
/// from his stints (`domain::career_stints`), the club he is with now for what he did since he
/// arrived. A save from before stints has none, so its whole season goes to his club.
///
/// Each row carries the days of its stint, and the day the season's stats began counting
/// (`career_rows_began_on`): the career projection places a row by them (#1402). That day
/// is read here, BEFORE the rollover overwrites it with its own (`world_year::note_rollover`
/// runs after this), so it is the start of the season that is ending, not of the next one. Older saves
/// without a recorded start still fall back to the calendar.
///
/// A season at no club stores no name: the screens say "free agent" in the player's language, and
/// an older save's stored English literal is read the same way.
///
/// Each row also keeps how he stood at the season's end: his rating and his true potential. They
/// are read here, before the turnover ages him, and are the same on every row of the season (a
/// potential not stored, 0, has none to record). The minutes and the average rating are each
/// club's own, from the stints. Only a row that exists (a club he appeared for) gets a snapshot.
pub(super) fn record_season_career_entries(game: &mut Game, season: u32) {
    let ending = OpenSeason {
        season,
        began_on: career_rows_began_on(game, season).map(str::to_string),
    };
    for player in game.players.iter_mut() {
        ending.write_rows(player, &game.teams);
    }
}

/// The season whose figures are counting now, for the career rows they become.
pub(crate) struct OpenSeason {
    season: u32,
    began_on: Option<String>,
}

impl OpenSeason {
    /// The season under way, for a player who leaves the game before it ends: his row is the one
    /// the next season end would have written.
    pub(crate) fn of(game: &Game) -> Self {
        let this_year = || u32::try_from(game.clock.today().year()).unwrap_or_default();
        let season = rollover_division(game).map_or_else(this_year, |division| division.season);
        Self {
            season,
            began_on: career_rows_began_on(game, season).map(str::to_string),
        }
    }

    pub(crate) fn write_rows(&self, player: &mut Player, teams: &[Team]) {
        let team_name = player
            .team_id
            .as_ref()
            .and_then(|tid| teams.iter().find(|t| &t.id == tid))
            .map(|t| t.name.clone())
            .unwrap_or_default();
        let team_id = player.team_id.clone().unwrap_or_default();

        let mut entries =
            player
                .season_stints
                .career_entries(self.season, &player.stats, &team_id, &team_name);
        for entry in &mut entries {
            entry.season_began_on = self.began_on.clone();
            entry.ovr = Some(player.ovr);
            entry.potential = (player.potential > 0).then_some(player.potential);
        }
        player.career.extend(entries);
    }
}

#[cfg(test)]
mod tests {
    use super::OpenSeason;
    use crate::end_of_season::open_world_year;
    use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
    use domain::player::Position;

    /// Given a player retiring before the first rollover, when his last row is written,
    /// then it carries the date the career opened.
    #[test]
    fn a_first_season_retiree_has_a_dated_final_row() {
        let mut player = rated_player("veteran", "user", Position::Forward, 68);
        player.stats.appearances = 4;
        let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![player]);
        open_world_year(&mut game);

        OpenSeason::of(&game).write_rows(&mut game.players[0], &game.teams);

        assert_eq!(
            game.players[0].career[0].season_began_on.as_deref(),
            Some("2026-09-01")
        );
    }
}
