//! The tier a rating puts a player in: the one definition of "elite" the game shares.
//!
//! A tier is read off a 1-99 rating, so it applies alike to a player's current `ovr` and to his
//! `potential` (the ceiling). The cut-offs sit on the measured shape of generated worlds
//! (ovr mean about 68, sd about 6.4): S is about mean + 2.1 sd, A about mean + 1.5 sd, which
//! makes S roughly 1 to 3% of senior players and A roughly 5 to 8%.

/// Lowest rating of an S-tier player.
pub const S_TIER_MIN_RATING: u8 = 81;
/// Lowest rating of an A-tier player.
pub const A_TIER_MIN_RATING: u8 = 77;
/// Lowest rating of a B-tier player: a solid first-team level, below the elite tiers. Unlike S and
/// A, it is not cut from the measured distribution; it is the maintainer's line for what the
/// screens call good.
pub const B_TIER_MIN_RATING: u8 = 70;

/// The four tiers, shared by players and, cut per role, by staff (`staff_tier`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS,
)]
pub enum PlayerTier {
    S,
    A,
    B,
    /// Everyone below B: the game names no lower tier.
    #[default]
    Rest,
}

/// The lowest rating of each of the S, A and B tiers: the one rule that turns a rating into a tier,
/// for players ([`PLAYER_CUT_OFFS`]) and, per role, for staff (`staff_tier`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TierCutOffs {
    pub(crate) s: u8,
    pub(crate) a: u8,
    pub(crate) b: u8,
}

impl TierCutOffs {
    /// `S` from `s` up, `A` from `a` to one below `s`, `B` from `b` to one below `a`, and `Rest`
    /// for everything lower.
    pub(crate) fn tier(&self, rating: u8) -> PlayerTier {
        if rating >= self.s {
            PlayerTier::S
        } else if rating >= self.a {
            PlayerTier::A
        } else if rating >= self.b {
            PlayerTier::B
        } else {
            PlayerTier::Rest
        }
    }
}

/// The players' cut-offs.
const PLAYER_CUT_OFFS: TierCutOffs = TierCutOffs {
    s: S_TIER_MIN_RATING,
    a: A_TIER_MIN_RATING,
    b: B_TIER_MIN_RATING,
};

/// The tier a 1-99 rating falls in: `S` from `S_TIER_MIN_RATING` (81) up, `A` from
/// `A_TIER_MIN_RATING` (77) to one below that, `B` from `B_TIER_MIN_RATING` (70) to one below A,
/// and `Rest` for everything lower. Works on `ovr` and on `potential` alike.
pub fn player_tier(rating: u8) -> PlayerTier {
    PLAYER_CUT_OFFS.tier(rating)
}

/// Whether `player` is A tier or better, or has the potential to be: the line the rules for unwanted
/// players draw between a talent and the rest.
pub(crate) fn is_a_tier(player: &domain::player::Player) -> bool {
    player.ovr.max(player.potential) >= A_TIER_MIN_RATING
}

/// The tier of every rating from 0 to 99, indexed by rating. The screens colour a rating by
/// looking it up here, so they never hold a cut-off of their own.
pub fn rating_tiers() -> Vec<PlayerTier> {
    (0..=99).map(player_tier).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the lowest S rating, when it is tiered, then it is S; one less is A.
    #[test]
    fn the_lowest_s_rating_is_s_and_one_less_is_a() {
        assert_eq!(player_tier(S_TIER_MIN_RATING), PlayerTier::S);
        assert_eq!(player_tier(S_TIER_MIN_RATING - 1), PlayerTier::A);
    }

    /// Given the lowest A rating, when it is tiered, then it is A; one less is B.
    #[test]
    fn the_lowest_a_rating_is_a_and_one_less_is_b() {
        assert_eq!(player_tier(A_TIER_MIN_RATING), PlayerTier::A);
        assert_eq!(player_tier(A_TIER_MIN_RATING - 1), PlayerTier::B);
    }

    /// Given the lowest B rating, when it is tiered, then it is B; one less is the rest.
    #[test]
    fn the_lowest_b_rating_is_b_and_one_less_is_the_rest() {
        assert_eq!(player_tier(B_TIER_MIN_RATING), PlayerTier::B);
        assert_eq!(player_tier(B_TIER_MIN_RATING - 1), PlayerTier::Rest);
    }

    /// Given the table of every rating's tier,
    /// When it is read at each side of both cut-offs,
    /// Then it covers 0 to 99, and the tier changes exactly at 77 and at 81.
    #[test]
    fn the_rating_table_changes_tier_exactly_at_the_cut_offs() {
        let table = rating_tiers();

        assert_eq!(table.len(), 100);
        assert_eq!(table[69], PlayerTier::Rest);
        assert_eq!(table[70], PlayerTier::B);
        assert_eq!(table[76], PlayerTier::B);
        assert_eq!(table[77], PlayerTier::A);
        assert_eq!(table[80], PlayerTier::A);
        assert_eq!(table[81], PlayerTier::S);
        assert_eq!(table[99], PlayerTier::S);
        assert_eq!(table[0], PlayerTier::Rest);
    }

    /// Given the ends of the 1-99 scale, when they are tiered, then 99 is S and 0 is the rest.
    #[test]
    fn the_ends_of_the_scale_are_tiered() {
        assert_eq!(player_tier(99), PlayerTier::S);
        assert_eq!(player_tier(0), PlayerTier::Rest);
    }
}
