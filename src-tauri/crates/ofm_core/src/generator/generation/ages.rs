//! How old a generated player is when nothing has fixed his age: the players a world opens with,
//! a youth scout's finds, and the free agents a nation is topped up with.

use rand::{Rng, RngExt};

use super::slots::is_youth_reserved_slot;

/// The age of [`OPENING_AGE_WEIGHTS`]' first entry.
const YOUNGEST: u32 = 17;

/// How often a player in a senior slot is each age from 17 to 35, out of the table's sum. A club's
/// first goalkeeper has ages of his own (`put_keeper_in_his_prime`).
///
/// The targets are the maintainer's for a new world (#869), youth slots counted in: 25 to 28% of
/// all players aged 20 or under, 5 to 7% aged 33 or over, and 20 to 30% of the world's best 100
/// aged 31 or over. Ages drawn evenly gave 34%, 11% and about 40%.
///
/// The top of the table is at 23 to 26 and not at the 26 to 30 of a player's best years, because
/// a generated player of 26 or more opens at his ceiling. A flatter top, with more players of 27 to
/// 31, left more of the best 100 past 31 five seasons later: 33% over eight worlds, where this one
/// leaves 30%. The price is that the same players are a crowd of veterans around season ten: 12% of
/// everyone is 33 or over then, where ages drawn evenly gave 6%.
const OPENING_AGE_WEIGHTS: [u32; 19] = [
    24, 27, 31, 35, // 17 to 20
    44, 60, 92, 112, // 21 to 24
    110, 88, 62, 48, // 25 to 28
    42, 39, 35, 31, // 29 to 32
    29, 26, 22, // 33 to 35
];

/// The age of a generated player in squad slot `slot`, which also says his position
/// (`position_for_slot`).
///
/// One slot per position group is kept for a player of 17 to 21, drawn evenly: a youth scout's
/// finds are then the same age in every position, and every club opens with an academy.
pub(super) fn roll_opening_age(slot: usize, rng: &mut impl Rng) -> u32 {
    if is_youth_reserved_slot(slot) {
        return rng.random_range(17..22);
    }
    senior_age_at(rng.random_range(0..OPENING_AGE_WEIGHTS.iter().sum::<u32>()))
}

/// The age `roll` lands on when the weights are laid end to end, the youngest first.
fn senior_age_at(roll: u32) -> u32 {
    let mut reached = 0;
    let years_past_youngest = OPENING_AGE_WEIGHTS
        .iter()
        .take_while(|weight| {
            reached += **weight;
            reached <= roll
        })
        .count();
    YOUNGEST + years_past_youngest as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::rng_from_u64;

    const DRAWS: usize = 200_000;
    /// A midfielder's slot that is not kept for a youngster, and the one that is.
    const SENIOR_SLOT: usize = 10;
    const YOUTH_SLOT: usize = 15;

    fn ages_drawn_for(slot: usize, count: usize, seed: u64) -> Vec<u32> {
        let mut rng = rng_from_u64(seed);
        (0..count)
            .map(|_| roll_opening_age(slot, &mut rng))
            .collect()
    }

    fn share_of(ages: &[u32], age: u32) -> f64 {
        ages.iter().filter(|drawn| **drawn == age).count() as f64 / ages.len() as f64
    }

    /// Given every roll there is,
    /// When each is read off the table,
    /// Then each age from 17 to 35 is given to exactly as many rolls as its weight.
    #[test]
    fn each_age_is_given_to_as_many_rolls_as_its_weight() {
        let rolls = OPENING_AGE_WEIGHTS.iter().sum::<u32>();
        let mut given = [0; OPENING_AGE_WEIGHTS.len()];
        for roll in 0..rolls {
            given[(senior_age_at(roll) - 17) as usize] += 1;
        }

        assert_eq!(given, OPENING_AGE_WEIGHTS);
    }

    /// Given a senior slot,
    /// When many players are drawn for it,
    /// Then each age from 17 to 35 comes up as often as the table says, and no other age does.
    #[test]
    fn a_senior_slot_draws_its_ages_in_the_shape_of_the_table() {
        let ages = ages_drawn_for(SENIOR_SLOT, DRAWS, 869);
        let total = f64::from(OPENING_AGE_WEIGHTS.iter().sum::<u32>());

        assert!(ages.iter().all(|age| (17..=35).contains(age)));
        for (age, weight) in (17..=35).zip(OPENING_AGE_WEIGHTS) {
            let (drawn, meant) = (share_of(&ages, age), f64::from(weight) / total);
            assert!(
                (drawn - meant).abs() < 0.003,
                "{:.2}% are {age}, the table says {:.2}%",
                drawn * 100.0,
                meant * 100.0
            );
        }
    }

    /// Given a slot kept for a youngster,
    /// When many players are drawn for it,
    /// Then they are 17 to 21, each age as often as the next: the table does not reach them.
    #[test]
    fn a_youth_slot_draws_seventeen_to_twenty_one_evenly() {
        let ages = ages_drawn_for(YOUTH_SLOT, DRAWS, 869);

        assert!(ages.iter().all(|age| (17..=21).contains(age)));
        for age in 17..=21 {
            let drawn = share_of(&ages, age);
            assert!(
                (drawn - 0.2).abs() < 0.005,
                "{:.2}% are {age}",
                drawn * 100.0
            );
        }
    }

    /// Given the same seed twice,
    /// When ages are drawn from it,
    /// Then they are the same ages: a world is made again from its seed.
    #[test]
    fn the_same_seed_draws_the_same_ages() {
        assert_eq!(
            ages_drawn_for(SENIOR_SLOT, 100, 7),
            ages_drawn_for(SENIOR_SLOT, 100, 7)
        );
    }
}
