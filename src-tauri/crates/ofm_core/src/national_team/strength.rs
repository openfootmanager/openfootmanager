//! A nation's strength: one rule for the World Cup's field, its seeding and the scoreline of every
//! international.
//!
//! It is the rating of the eleven the nation would field, each player in the slot he would play,
//! by the rating of an eleven that clubs use (`club_rating::mean_slot_rating`).

use domain::player::Player;

use crate::player_rating::formation_slots;
use crate::turn::squad::first_choice_eleven;

/// National teams carry no tactics of their own, so they line up in the same default a new club
/// does (`Team::new`).
const FORMATION: &str = "4-4-2";

/// How many of its players a nation calls up.
const SQUAD_SIZE: usize = 23;

/// A nation with nobody to field. Every player rates at least 1 in any slot, so this is below any
/// nation that has one, and it is never picked or seeded ahead of it. A match against it is one-sided
/// but ordinary: the scoreline keeps each side's expected goals within bounds.
const NOBODY: f64 = 0.0;

/// The squad a nation calls up from `pool`: its highest overalls, ties in the order of `pool`.
pub(crate) fn called_up<'a>(pool: &[&'a Player]) -> Vec<&'a Player> {
    let mut squad = pool.to_vec();
    squad.sort_by_key(|player| std::cmp::Reverse(player.ovr));
    squad.truncate(SQUAD_SIZE);
    squad
}

/// The side a nation fields from `squad`, in slot order. Picked the way club first-choice elevens
/// are: a flat `ovr` ranking could field three goalkeepers and no defender.
pub(super) fn fielded_eleven<'a>(squad: &[&'a Player]) -> Vec<&'a Player> {
    first_choice_eleven(squad, FORMATION)
}

/// The strength of the side `eleven`, in slot order. A short side is rated on the players it has.
pub(super) fn eleven_strength(eleven: &[&Player]) -> f64 {
    if eleven.is_empty() {
        return NOBODY;
    }
    crate::club_rating::mean_slot_rating(&formation_slots(FORMATION), eleven)
}

/// The strength of a nation whose players are `pool`: the side it would field if it called up a
/// squad from them today.
pub(crate) fn nation_strength(pool: &[&Player]) -> f64 {
    eleven_strength(&fielded_eleven(&called_up(pool)))
}

#[cfg(test)]
mod tests {
    use super::nation_strength;
    use crate::test_support::{natural_eleven, rated_player};
    use domain::player::{Player, Position};

    fn strength_of(players: &[Player]) -> f64 {
        nation_strength(&players.iter().collect::<Vec<_>>())
    }

    fn strikers(count: usize, rating: u8) -> Vec<Player> {
        (0..count)
            .map(|n| rated_player(&format!("st{n}"), "none", Position::Forward, rating))
            .collect()
    }

    /// Given a nation with nobody, and one whose only player is a striker rated 1
    /// When their strengths are worked out
    /// Then the first is 0 and the second is above it
    #[test]
    fn a_nation_with_nobody_is_below_any_nation_with_a_player() {
        assert_eq!(strength_of(&[]), 0.0);
        assert!(strength_of(&strikers(1, 1)) > 0.0);
    }

    /// Given a nation of 23 strikers rated 85, and the same nation with a goalkeeper rated 60
    /// When their strengths are worked out
    /// Then they are equal: the goalkeeper is not among the 23 called up, so he would not play
    #[test]
    fn a_player_outside_the_squad_called_up_does_not_count() {
        let squad = strikers(23, 85);
        let mut with_a_keeper = squad.clone();
        with_a_keeper.push(rated_player("gk", "none", Position::Goalkeeper, 60));

        assert_eq!(strength_of(&with_a_keeper), strength_of(&squad));
    }

    /// Given a natural eleven rated 80, and the same nation with eleven more rated 60
    /// When their strengths are worked out
    /// Then they are equal: only the side that would play is rated
    #[test]
    fn players_who_would_not_start_do_not_count() {
        let eleven = natural_eleven("xi", "none", 80);
        let mut with_reserves = eleven.clone();
        with_reserves.extend(natural_eleven("res", "none", 60));

        assert_eq!(strength_of(&with_reserves), strength_of(&eleven));
    }
}
