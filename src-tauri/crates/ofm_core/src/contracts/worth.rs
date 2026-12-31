//! What a player is worth now: from his rating and his age (#1535, #1539).
//!
//! One source for the number. The world generator prices every player it makes with it, and a
//! renewal asks for the wage that worth implies, so a player's pay follows his ability and not
//! the wage he happens to have. A player's stored `market_value` is brought up to it three times
//! a year (`market_value::refresh_market_values`) and can carry an author's price, which is why
//! this takes the rating and age themselves.

use super::consts::{MARKET_VALUE_TO_WAGE_RATIO, MINIMUM_DEFAULT_WAGE};
use domain::date::Day;
use domain::player::Player;

/// What age does to worth: the young are valued for the years in front of them, the old for few.
fn age_factor(age: i32) -> f64 {
    if age <= 23 {
        1.5
    } else if age <= 28 {
        1.2
    } else if age <= 32 {
        0.8
    } else {
        0.4
    }
}

/// A player's worth, in the game's money, at `ovr` and `age`: the square of his rating, 500 a
/// point, times the factor for his age.
pub fn player_worth(ovr: u32, age: i32) -> u64 {
    (f64::from(ovr).powi(2) * 500.0 * age_factor(age)) as u64
}

/// What `player` is worth on `date`: from his rating now and his age that day.
pub(crate) fn worth_on(player: &Player, date: Day) -> u64 {
    worth_rated(player, player.ovr, date)
}

/// What `player` would be worth on `date` if he were rated `rating`.
pub(super) fn worth_rated(player: &Player, rating: u8, date: Day) -> u64 {
    let age = domain::age::age_on_or_unknown(date.into(), &player.date_of_birth);
    player_worth(u32::from(rating), age)
}

/// The weekly wage a player of `worth` is paid: a two-hundredth of it, never less than the least
/// anyone is paid.
pub fn weekly_wage_for_worth(worth: u64) -> u32 {
    u32::try_from((worth / MARKET_VALUE_TO_WAGE_RATIO).max(MINIMUM_DEFAULT_WAGE))
        .unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a player rated 80
    /// When his worth is worked out at each side of the age bands
    /// Then it is 4,800,000 up to 23, 3,840,000 from 24 to 28, 2,560,000 from 29 to 32 and
    ///      1,280,000 from 33
    #[test]
    fn worth_steps_down_with_each_age_band() {
        let worth = |age| player_worth(80, age);

        assert_eq!(
            [
                worth(23),
                worth(24),
                worth(28),
                worth(29),
                worth(32),
                worth(33)
            ],
            [
                4_800_000, 3_840_000, 3_840_000, 2_560_000, 2_560_000, 1_280_000
            ]
        );
    }

    /// Given the same age
    /// When a player rated 80 and one rated 70 are compared
    /// Then the better one is worth more, by the square of the rating
    #[test]
    fn worth_follows_the_square_of_the_rating() {
        assert_eq!(
            [player_worth(80, 26), player_worth(70, 26)],
            [3_840_000, 2_940_000]
        );
    }

    /// Given a worth of 4,800,000, one of 100 and one of 0
    /// When the weekly wage for each is worked out
    /// Then the first is 24,000 and the others are the least anyone is paid, 500
    #[test]
    fn a_wage_is_a_two_hundredth_of_worth_and_never_below_the_minimum() {
        assert_eq!(
            [
                weekly_wage_for_worth(4_800_000),
                weekly_wage_for_worth(100),
                weekly_wage_for_worth(0)
            ],
            [24_000, 500, 500]
        );
    }
}
