//! What a club earns each week without anyone signing a deal for it: its standing commercial
//! income (#669).
//!
//! Every club, the player's included, has a shirt sponsor, a shop and a place in somebody's
//! broadcast package; before this module only the gate and prize money paid an AI club, so its
//! income stood still while its wages rose. One rule gives each club its three parts from its
//! reputation and its division's tier, so the user and the AI are paid by the same function.
//!
//! The player's own sponsor deals (`Team::sponsorship`, from an offer or a pitch) are a separate
//! source, paid on top as `CashKind::Sponsorship`: a deal the player chooses must stay worth
//! choosing, which it would not if it replaced a standing income of about the same size.
//!
//! The constants are fitted by `season-harness`'s economy measurement (`measure_economy`), not by
//! hand, on the opening world: the median wage over revenue near 0.65 and the 90th percentile under
//! 1.2, income rising with reputation. They are one fit: change one and measure again.

/// Reputation runs 0 to 1000; a rating above it earns what 1000 does.
const REPUTATION_SCALE: u32 = 1_000;

/// Shirt, stadium and kit sponsors: a floor every club has plus a share that grows with reputation.
const SPONSORSHIP_FLOOR_PER_WEEK: i64 = 11_400;
const SPONSORSHIP_PER_REPUTATION_POINT: i64 = 43;

/// The shop and the membership scheme.
const MERCHANDISE_FLOOR_PER_WEEK: i64 = 8_500;
const MERCHANDISE_PER_REPUTATION_POINT: i64 = 30;

/// Broadcast money is shared by division, not by how famous a club is: what a division's clubs
/// are paid each week, from the top flight down. A club in no listed division and any tier below
/// the table take the last value.
const BROADCAST_PER_WEEK_BY_TIER: [i64; 4] = [21_000, 14_000, 9_500, 5_700];

use std::collections::HashMap;

use crate::game::Game;

/// A club's standing commercial income for one week, in whole euros, by source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeeklyCommercial {
    pub sponsorship: i64,
    pub merchandise: i64,
    pub broadcast: i64,
}

impl WeeklyCommercial {
    pub fn total(&self) -> i64 {
        self.sponsorship + self.merchandise + self.broadcast
    }
}

/// What every club earns in a week, worked out once for all of them: its reputation and the tier
/// of the division it plays in, ranked once for the world.
pub(super) fn weekly_commercial_by_club(game: &Game) -> HashMap<String, i64> {
    let tiers = crate::end_of_season::ladder_tiers(game);
    let only_table = super::league_position::only_ladder_table(game);
    game.teams
        .iter()
        .map(|team| {
            let tier = super::league_position::division_tier(game, &tiers, only_table, &team.id);
            (
                team.id.clone(),
                weekly_commercial(team.reputation, tier).total(),
            )
        })
        .collect()
}

/// What `club_id` earns in a week, for one club (the finance snapshot). Zero for a club that is not
/// in the game.
pub(super) fn weekly_commercial_income(game: &Game, club_id: &str) -> i64 {
    let tiers = crate::end_of_season::ladder_tiers(game);
    let only_table = super::league_position::only_ladder_table(game);
    game.teams
        .iter()
        .find(|team| team.id == club_id)
        .map_or(0, |team| {
            let tier = super::league_position::division_tier(game, &tiers, only_table, club_id);
            weekly_commercial(team.reputation, tier).total()
        })
}

/// What a club of `reputation` in a division of `tier` (1 is the top flight; `None` for a
/// division that has none) earns in a week.
pub fn weekly_commercial(reputation: u32, tier: Option<u32>) -> WeeklyCommercial {
    let reputation = i64::from(reputation.min(REPUTATION_SCALE));
    let last_tier = BROADCAST_PER_WEEK_BY_TIER.len() - 1;
    let broadcast_index = tier
        .and_then(|tier| usize::try_from(tier.saturating_sub(1)).ok())
        .map_or(last_tier, |index| index.min(last_tier));
    WeeklyCommercial {
        sponsorship: SPONSORSHIP_FLOOR_PER_WEEK + SPONSORSHIP_PER_REPUTATION_POINT * reputation,
        merchandise: MERCHANDISE_FLOOR_PER_WEEK + MERCHANDISE_PER_REPUTATION_POINT * reputation,
        broadcast: BROADCAST_PER_WEEK_BY_TIER[broadcast_index],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given two clubs in one division, one more famous than the other
    /// When their commercial income is asked
    /// Then the more famous club earns more from its sponsors and its shop, and the same from
    ///      broadcasting
    #[test]
    fn sponsorship_and_merchandise_rise_with_reputation_and_broadcast_does_not() {
        let small = weekly_commercial(300, Some(2));
        let large = weekly_commercial(800, Some(2));

        assert!(large.sponsorship > small.sponsorship);
        assert!(large.merchandise > small.merchandise);
        assert_eq!(large.broadcast, small.broadcast);
        assert!(large.total() > small.total());
    }

    /// Given a club with no reputation at all
    /// When its commercial income is asked
    /// Then it still earns the floor of each source: no club earns nothing
    #[test]
    fn every_club_earns_a_floor() {
        let nobody = weekly_commercial(0, Some(4));

        assert_eq!(nobody.sponsorship, 11_400);
        assert_eq!(nobody.merchandise, 8_500);
        assert_eq!(nobody.broadcast, 5_700);
    }

    /// Given the same reputation in each division from the top flight down
    /// When broadcast income is asked
    /// Then it falls with the tier and is paid the same to every club of a division
    #[test]
    fn broadcast_is_paid_by_division_from_the_top_down() {
        let by_tier: Vec<i64> = (1..=4)
            .map(|tier| weekly_commercial(500, Some(tier)).broadcast)
            .collect();

        assert_eq!(by_tier, vec![21_000, 14_000, 9_500, 5_700]);
        assert_eq!(
            weekly_commercial(100, Some(1)).broadcast,
            weekly_commercial(900, Some(1)).broadcast
        );
    }

    /// Given a division with no tier, and a tier below the table
    /// When broadcast income is asked
    /// Then both are paid what the lowest listed tier is paid
    #[test]
    fn a_division_with_no_tier_or_one_below_the_table_takes_the_lowest_broadcast() {
        let lowest = weekly_commercial(500, Some(4)).broadcast;

        assert_eq!(weekly_commercial(500, None).broadcast, lowest);
        assert_eq!(weekly_commercial(500, Some(9)).broadcast, lowest);
    }

    /// Given a reputation past the scale
    /// When commercial income is asked
    /// Then it earns what 1000 earns
    #[test]
    fn reputation_past_the_scale_earns_what_the_scale_ends_at() {
        assert_eq!(
            weekly_commercial(5_000, Some(1)),
            weekly_commercial(1_000, Some(1))
        );
    }

    /// Given reputations from 0 to 1000 in the top flight
    /// When the three sources are added
    /// Then the total is their sum and never falls as reputation rises
    #[test]
    fn the_total_is_the_three_sources_and_never_falls_with_reputation() {
        let mut previous = 0;
        for reputation in (0..=1_000).step_by(50) {
            let week = weekly_commercial(reputation, Some(1));
            assert_eq!(
                week.total(),
                week.sponsorship + week.merchandise + week.broadcast
            );
            assert!(week.total() >= previous);
            previous = week.total();
        }
    }
}
