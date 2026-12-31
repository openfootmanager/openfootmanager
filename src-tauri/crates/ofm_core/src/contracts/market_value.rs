//! The value a player is stored with: how it follows him, and what is remembered of the price an
//! author gave him (#1539).
//!
//! A value is what the market works from: what clubs offer, what a sale is judged against. What a
//! player asks for, his renewals and the wage budgets are worked from [`worth_on`] itself and never
//! from the stored value, so an update of the values moves none of them.

use super::worth::{player_worth, worth_on, worth_rated};
use crate::game::Game;
use crate::generator::package::{MAX_AUTHORED_VALUE, RATING_MAX};
use crate::player_rating::natural_rating_from;
use domain::date::Day;
use domain::player::{AuthoredValue, Player};
use std::collections::HashSet;

/// Notes, on the day a career opens, what each player an author priced is worth, so his price can
/// be measured from it later. A figure already noted is kept.
///
/// A world imported as plain JSON brings values with no mark of who set them, so a value the
/// formula cannot give is taken for an author's.
pub fn remember_authored_values(game: &mut Game) {
    let today = game.clock.today();
    let formula = every_worth();
    for player in game.players.iter_mut().filter(|player| !player.retired) {
        if player.authored_value.is_none() && !formula.contains(&player.market_value) {
            player.authored_value = Some(AuthoredValue {
                value: player.market_value,
                worth_at_start: 0,
            });
        }
        if player
            .authored_value
            .is_some_and(|authored| authored.worth_at_start == 0)
        {
            let worth = opening_worth(player, today);
            note_starting_worth(player, worth);
        }
    }
}

/// What he is worth on the day the career opens. A world file may leave his rating out, and the game
/// fills it in later, so it is worked out here as it will be then.
fn opening_worth(player: &Player, on: Day) -> u64 {
    let rating = match player.ovr {
        0 => natural_rating_from(player, &player.attributes),
        rated => rated,
    };
    worth_rated(player, rating, on)
}

/// Notes `worth` as what a player with an author's price is measured from, unless that is noted
/// already.
fn note_starting_worth(player: &mut Player, worth: u64) {
    if let Some(authored) = player.authored_value.as_mut()
        && authored.worth_at_start == 0
    {
        authored.worth_at_start = worth;
    }
}

/// Values every player who still plays at what he is worth today, or at his author's price moved
/// in proportion to it. Changes nothing else: no dice, no message, no offer already made.
///
/// A player whose rating has not been worked out yet (`ovr` 0) keeps his value until it is.
pub fn refresh_market_values(game: &mut Game) {
    let today = game.clock.today();
    for player in &mut game.players {
        if player.retired || player.ovr == 0 {
            continue;
        }
        let worth = worth_on(player, today);
        note_starting_worth(player, worth);
        player.market_value = value_at_worth(player.authored_value, worth);
    }
}

/// [`refresh_market_values`], if today is 1 January or 1 July: called as a day begins and as a
/// career opens. The third update of a year is with the world's yearly work, which has no fixed day.
pub(crate) fn refresh_market_values_on_update_day(game: &mut Game) {
    let today = game.clock.today();
    if matches!((today.month(), today.day()), (1, 1) | (7, 1)) {
        refresh_market_values(game);
    }
}

/// The value of a player worth `worth` now: that, or his author's price moved in proportion to it.
fn value_at_worth(authored: Option<AuthoredValue>, worth: u64) -> u64 {
    let Some(authored) = authored else {
        return worth;
    };
    let in_proportion =
        u128::from(authored.value) * u128::from(worth) / u128::from(authored.worth_at_start.max(1));
    u64::try_from(in_proportion).map_or(MAX_AUTHORED_VALUE, |value| value.min(MAX_AUTHORED_VALUE))
}

/// Every figure the formula can give a player, and the 0 of a player who was given no value. A
/// rating never passes [`RATING_MAX`], so a figure only a higher one would give is an author's.
fn every_worth() -> HashSet<u64> {
    (0..=u32::from(RATING_MAX))
        .flat_map(|rating| (0..=60).map(move |age| player_worth(rating, age)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::{expected_wage, reference_player_wage, renewal_ask};
    use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
    use domain::player::{Position, TransferOffer, TransferOfferStatus};

    /// A free agent born on `born`, rated `rating`.
    fn free_agent(born: &str, rating: u8) -> Player {
        let mut player = rated_player("p", "", Position::Striker, rating);
        player.team_id = None;
        player.date_of_birth = born.into();
        player
    }

    fn offer_of(fee: u64) -> TransferOffer {
        TransferOffer {
            id: "offer".into(),
            from_team_id: "buyer".into(),
            fee,
            wage_offered: 0,
            last_manager_fee: None,
            negotiation_round: 1,
            suggested_counter_fee: None,
            status: TransferOfferStatus::Pending,
            date: "2026-08-30".into(),
            registration_date: None,
            registration_failure_reason: None,
            closed_on: None,
            club_mood: None,
        }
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

    /// Given a world file whose player is valued at 7,500,000, what the formula would give a rating
    ///       of 100, which nobody has
    /// When the career opens
    /// Then that is taken for an author's price
    #[test]
    fn a_value_only_an_impossible_rating_would_give_is_an_authors_price() {
        let mut player = free_agent("2000-01-01", 80);
        player.market_value = 7_500_000;

        assert_eq!(
            remembered(player),
            Some(AuthoredValue {
                value: 7_500_000,
                worth_at_start: 3_840_000,
            })
        );
    }

    /// Given a world file whose player is valued at 7,350,750, the most the formula gives: a
    ///       rating of 99 at 23
    /// When the career opens
    /// Then nothing is noted
    #[test]
    fn the_highest_value_the_formula_gives_is_no_authors_price() {
        let mut player = free_agent("2000-01-01", 80);
        player.market_value = 7_350_750;

        assert_eq!(remembered(player), None);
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

    /// Given a world file that gives no rating to a player priced at 9,000,000, who is 23 on the day
    ///       the career opens and turns 24 before the next update
    /// When the game has rated him, and the values are updated on 1 January
    /// Then his price is 7,200,000: it fell with his age, so it was measured from the opening day
    #[test]
    fn an_authored_price_without_a_rating_is_measured_from_the_opening_day() {
        let mut unrated = free_agent("2002-12-01", 80);
        unrated.ovr = 0;
        unrated.market_value = 9_000_000;
        let mut game = game_with_user_at_user(vec![], vec![unrated]);
        remember_authored_values(&mut game);
        let new_year = Day::from_ymd(2027, 1, 1).unwrap();
        game.clock.current_date = new_year.noon().into();
        crate::player_rating::refresh_player_derived(&mut game.players[0], new_year);

        refresh_market_values(&mut game);

        assert_eq!(game.players[0].market_value, 7_200_000);
    }

    /// `player`'s value after an update on 1 September 2026.
    fn refreshed(player: Player) -> u64 {
        let mut game = game_with_user_at_user(vec![], vec![player]);
        refresh_market_values(&mut game);
        game.players[0].market_value
    }

    fn authored(mut player: Player, value: u64, worth_at_start: u64) -> Player {
        player.market_value = value;
        player.authored_value = Some(AuthoredValue {
            value,
            worth_at_start,
        });
        player
    }

    /// Given a player generated at 27 rated 75, so valued 3,375,000, who is now 29 and rated 78
    /// When the values are updated
    /// Then his is 2,433,600, what the formula gives a 29-year-old rated 78
    #[test]
    fn a_value_follows_the_rating_and_the_age() {
        let mut player = free_agent("1997-01-01", 78);
        player.market_value = 3_375_000;

        assert_eq!(refreshed(player), 2_433_600);
    }

    /// Given a retired player still on the roster, valued 1,000,000
    /// When the values are updated
    /// Then his is left as it was
    #[test]
    fn a_retired_player_keeps_his_value() {
        let mut player = free_agent("1988-01-01", 70);
        player.market_value = 1_000_000;
        player.retired = true;

        assert_eq!(refreshed(player), 1_000_000);
    }

    /// Given a player whose rating has not been worked out, valued 1,000,000
    /// When the values are updated
    /// Then his is left as it was, not set to nothing
    #[test]
    fn a_player_with_no_rating_yet_keeps_his_value() {
        let mut player = free_agent("2000-01-01", 0);
        player.market_value = 1_000_000;

        assert_eq!(refreshed(player), 1_000_000);
    }

    /// Given a star priced at 100,000,000 when he was 24, rated 94 and worth 5,301,600
    /// When the values are updated with his rating and age band as they were
    /// Then his price is exactly the author's
    #[test]
    fn an_authored_price_stands_while_the_player_is_what_he_was() {
        let star = authored(free_agent("2000-01-01", 94), 100_000_000, 5_301_600);

        assert_eq!(refreshed(star), 100_000_000);
    }

    /// Given the same star, now 29 and still rated 94, so worth 3,534,400: two thirds of what he was
    /// When the values are updated
    /// Then his price is two thirds of the author's
    #[test]
    fn an_authored_price_falls_in_proportion_as_the_player_ages() {
        let star = authored(free_agent("1997-01-01", 94), 100_000_000, 5_301_600);

        assert_eq!(refreshed(star), 66_666_666);
    }

    /// Given an authored price updated once, down to two thirds
    /// When the values are updated again the same day
    /// Then it is the same: each update is worked from the author's price, not from the last one
    #[test]
    fn a_second_update_does_not_shrink_an_authored_price_again() {
        let star = authored(free_agent("1997-01-01", 94), 100_000_000, 5_301_600);
        let mut game = game_with_user_at_user(vec![], vec![star]);
        refresh_market_values(&mut game);

        refresh_market_values(&mut game);

        assert_eq!(game.players[0].market_value, 66_666_666);
    }

    /// Given a boy priced at the highest value an author may write, now worth some 24 times what
    ///       he was
    /// When the values are updated
    /// Then his price is that highest value, and nothing overflows
    #[test]
    fn an_authored_price_never_passes_the_highest_an_author_may_write() {
        let boy = authored(free_agent("2004-01-01", 98), MAX_AUTHORED_VALUE, 300_000);

        assert_eq!(refreshed(boy), MAX_AUTHORED_VALUE);
    }

    /// Given a player with an author's price of 9,000,000 and no note of what he was worth then
    /// When the values are updated
    /// Then the price stands, and what he is worth today, 3,840,000, is noted to measure it from
    #[test]
    fn an_authored_price_with_no_starting_worth_is_measured_from_today() {
        let player = authored(free_agent("2000-01-01", 80), 9_000_000, 0);
        let mut game = game_with_user_at_user(vec![], vec![player]);

        refresh_market_values(&mut game);

        let player = &game.players[0];
        assert_eq!(player.market_value, 9_000_000);
        assert_eq!(
            player.authored_value,
            Some(AuthoredValue {
                value: 9_000_000,
                worth_at_start: 3_840_000,
            })
        );
    }

    /// Given a club offered 3,000,000 for a player who is now worth 1,280,000
    /// When the values are updated
    /// Then the offer on the table is still 3,000,000
    #[test]
    fn an_offer_already_made_is_not_changed() {
        let mut player = free_agent("1990-01-01", 80);
        player.market_value = 3_000_000;
        player.transfer_offers.push(offer_of(3_000_000));
        let mut game = game_with_user_at_user(vec![], vec![player]);

        refresh_market_values(&mut game);

        let player = &game.players[0];
        assert_eq!(player.market_value, 1_280_000);
        let offer = &player.transfer_offers[0];
        assert_eq!(
            (offer.fee, &offer.status),
            (3_000_000, &TransferOfferStatus::Pending)
        );
    }

    /// Given the user's player on 12,000 a week and a free agent with no wage, each stored at a
    ///       tenth of what he is worth, and a club asking what they want
    /// When the values are updated
    /// Then what the first asks to renew, what the second asks, and the wage talks with him are
    ///      measured against are what they were: none of them reads the stored value
    #[test]
    fn an_update_moves_nothing_a_player_asks_for() {
        let mut ours = rated_player("ours", "user", Position::Striker, 80);
        ours.stage_wage(12_000);
        ours.market_value = 256_000;
        let mut free = free_agent("2000-01-01", 80);
        free.market_value = 384_000;
        let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![ours, free]);
        let today = game.clock.today();
        let asked = |game: &Game| {
            let [ours, free] = [&game.players[0], &game.players[1]];
            [
                renewal_ask(ours, &game.teams[0], today),
                expected_wage(free, &game.teams[0], today),
                reference_player_wage(free, today),
            ]
        };
        let before = asked(&game);

        refresh_market_values(&mut game);

        assert_eq!(game.players[0].market_value, 2_560_000);
        assert_eq!(asked(&game), before);
    }
}
