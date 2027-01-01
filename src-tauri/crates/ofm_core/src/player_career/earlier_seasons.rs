//! Whether a player's career began before the seasons the world has on record.

use domain::player::Player;

use crate::game::Game;
use crate::generator::opening_player_age;

/// The age on 1 July from which a player is taken to have played that season.
const SENIOR_AGE: i32 = 18;

/// A new world has the last few seasons of every player on record, because they were played as it was
/// built, and nothing earlier unless an author wrote it. So a player who was a senior the season before
/// them, and has no row from then, had seasons nobody kept. In a world that played none, and in a save
/// from before that was noted, nobody can tell.
pub(super) fn are_unrecorded(game: &Game, player: &Player) -> bool {
    let Some(first_played) = game.world_history.first_played_season else {
        return false;
    };
    let was_a_senior = i32::try_from(first_played)
        .ok()
        .and_then(|first| opening_player_age(&player.date_of_birth, first - 1))
        .is_some_and(|age| age >= SENIOR_AGE);
    was_a_senior
        && player
            .career
            .iter()
            .all(|entry| entry.season >= first_played)
}

#[cfg(test)]
mod tests {
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::player_career::player_career;
    use crate::test_support::uniform_attributes;
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::player::{CareerEntry, Player, Position};

    /// A career of 2033, in a world whose seasons from `first_played` were played as it was built.
    fn world(first_played: Option<u32>) -> Game {
        let manager = Manager::new(
            "m1".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "GB".to_string(),
        );
        let clock = GameClock::new(Day::from_ymd(2033, 7, 1).unwrap().noon().into());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.world_history.first_played_season = first_played;
        game
    }

    /// A free agent born on `date_of_birth`, with a season on record at a club in each of `seasons`.
    fn player(date_of_birth: &str, seasons: &[u32]) -> Player {
        let mut player = Player::new(
            "p1".to_string(),
            "P. One".to_string(),
            "Player One".to_string(),
            date_of_birth.to_string(),
            "GB".to_string(),
            Position::Striker,
            uniform_attributes(60),
        );
        player.career = seasons
            .iter()
            .map(|season| CareerEntry {
                season: *season,
                team_id: "club".to_string(),
                appearances: 20,
                ..Default::default()
            })
            .collect();
        player
    }

    fn says_so(game: &Game, player: &Player) -> bool {
        player_career(game, player).earlier_seasons_unrecorded
    }

    const PLAYED_FROM_2030: Option<u32> = Some(2030);
    const AGED_30: &str = "2003-01-01";

    /// Given a world that played its seasons from 2030, and a player of 30 with those three on record
    /// When his career is read
    /// Then it says that earlier seasons are not recorded
    #[test]
    fn a_veteran_with_the_played_seasons_alone_has_earlier_ones_unrecorded() {
        let player = player(AGED_30, &[2030, 2031, 2032]);

        assert!(says_so(&world(PLAYED_FROM_2030), &player));
    }

    /// Given the same world, and a player of 30 whose author wrote his seasons from 2024
    /// When his career is read
    /// Then it does not: what came before is on record
    #[test]
    fn an_authors_earlier_seasons_are_recorded() {
        let player = player(AGED_30, &[2024, 2025]);

        assert!(!says_so(&world(PLAYED_FROM_2030), &player));
    }

    /// Given the same world, and a player of 30 whose author wrote only his season of 2032
    /// When his career is read
    /// Then it says so, which is true of him too
    #[test]
    fn an_authors_later_season_alone_leaves_the_earlier_ones_unrecorded() {
        let player = player(AGED_30, &[2032]);

        assert!(says_so(&world(PLAYED_FROM_2030), &player));
    }

    /// Given the same world, and a free agent of 30 with no season at all
    /// When his career is read
    /// Then it says so, where an empty career would look like a fault
    #[test]
    fn a_free_agent_without_a_season_has_earlier_ones_unrecorded() {
        let career = player_career(&world(PLAYED_FROM_2030), &player(AGED_30, &[]));

        assert!(career.by_season.is_empty());
        assert!(career.earlier_seasons_unrecorded);
    }

    /// Given a world that played no season, which is what a save from before this was kept reads as
    /// When the career of a player of 30 is read
    /// Then it does not say so
    #[test]
    fn a_world_that_played_no_season_says_nothing() {
        let player = player(AGED_30, &[2030, 2031, 2032]);

        assert!(!says_so(&world(None), &player));
    }

    /// Given the same world, and one player who turned 18 on 1 July 2029 and one a day younger
    /// When their careers are read
    /// Then only the first says so: the other was 17 the season before, and his career began with the
    ///      seasons on record
    #[test]
    fn a_player_of_17_the_season_before_has_none_missing() {
        let game = world(PLAYED_FROM_2030);

        assert!(says_so(&game, &player("2011-07-01", &[2030, 2031, 2032])));
        assert!(!says_so(&game, &player("2011-07-02", &[2030, 2031, 2032])));
    }
}
