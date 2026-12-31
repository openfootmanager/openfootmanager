//! The value a player is stored with, and what is remembered of the price an author gave him
//! (#1539).

use super::worth::{player_worth, worth_on};
use crate::game::Game;
use domain::player::AuthoredValue;
use std::collections::HashSet;

/// Notes, on the day a career opens, what each player an author priced is worth, so his price can
/// be measured from it later. A figure already noted is kept.
///
/// A world imported as plain JSON brings values with no mark of who set them, so a value the
/// formula cannot give is taken for an author's.
pub fn remember_authored_values(game: &mut Game) {
    let today = game.clock.current_date.date_naive();
    let formula = every_worth();
    for player in game.players.iter_mut().filter(|player| !player.retired) {
        if player.authored_value.is_none() && !formula.contains(&player.market_value) {
            player.authored_value = Some(AuthoredValue {
                value: player.market_value,
                worth_at_start: 0,
            });
        }
        let worth = worth_on(player, today);
        if let Some(authored) = player.authored_value.as_mut()
            && authored.worth_at_start == 0
        {
            authored.worth_at_start = worth;
        }
    }
}

/// Every figure the formula can give, 0 included.
fn every_worth() -> HashSet<u64> {
    (0..=100)
        .flat_map(|rating| (0..=60).map(move |age| player_worth(rating, age)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{game_with_user_at_user, rated_player};
    use domain::player::{Player, Position};

    /// A free agent born on `born`, rated `rating`.
    fn free_agent(born: &str, rating: u8) -> Player {
        let mut player = rated_player("p", "", Position::Striker, rating);
        player.team_id = None;
        player.date_of_birth = born.into();
        player
    }

    fn remembered(player: Player) -> Option<AuthoredValue> {
        let mut game = game_with_user_at_user(vec![], vec![player]);
        remember_authored_values(&mut game);
        game.players[0].authored_value
    }

    /// Given a free agent rated 94 whose author priced him at 100,000,000, and who turned 24 the day
    ///       before the career opens on 1 September 2026
    /// When the career opens
    /// Then what he is worth at 24, 5,301,600, is noted beside the price
    #[test]
    fn an_authored_price_is_noted_with_the_worth_of_the_opening_day() {
        let mut star = free_agent("2002-08-31", 94);
        star.market_value = 100_000_000;
        star.authored_value = Some(AuthoredValue {
            value: 100_000_000,
            worth_at_start: 0,
        });

        assert_eq!(
            remembered(star),
            Some(AuthoredValue {
                value: 100_000_000,
                worth_at_start: 5_301_600,
            })
        );
    }

    /// Given a career whose authored prices were noted when it opened
    /// When another career opens from it, with the player rated higher
    /// Then the first note stands
    #[test]
    fn a_worth_already_noted_is_kept() {
        let mut star = free_agent("2002-08-31", 94);
        let noted = AuthoredValue {
            value: 100_000_000,
            worth_at_start: 1_000_000,
        };
        star.authored_value = Some(noted);

        assert_eq!(remembered(star), Some(noted));
    }

    /// Given a player with no author's price, valued at the 3,840,000 the formula gives him
    /// When the career opens
    /// Then nothing is noted
    #[test]
    fn a_value_the_formula_gives_is_no_authors_price() {
        let mut player = free_agent("2000-01-01", 80);
        player.market_value = 3_840_000;

        assert_eq!(remembered(player), None);
    }

    /// Given a world file whose player is valued at 9,000,000, more than the formula ever gives
    /// When the career opens
    /// Then that is taken for an author's price
    #[test]
    fn a_world_files_value_the_formula_cannot_give_is_an_authors_price() {
        let mut player = free_agent("2000-01-01", 80);
        player.market_value = 9_000_000;

        assert_eq!(
            remembered(player),
            Some(AuthoredValue {
                value: 9_000_000,
                worth_at_start: 3_840_000,
            })
        );
    }

    /// Given a world file that gives a player no value
    /// When the career opens
    /// Then 0 is not taken for an author's price: he would be free for ever
    #[test]
    fn a_world_files_missing_value_is_no_authors_price() {
        let mut player = free_agent("2000-01-01", 80);
        player.market_value = 0;

        assert_eq!(remembered(player), None);
    }
}
