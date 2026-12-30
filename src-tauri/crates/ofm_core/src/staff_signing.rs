//! Which staff a club can sign: the club's reputation caps the best tier it can attract (#1490). A
//! club in the top tenth of all clubs by reputation can sign an S-tier staff member, one in the top
//! two in five an A-tier one, and any club a B-tier or lesser one. The one rule for every club, the
//! player's included; a candidate's tier is his own role's (`staff_tier`).

use domain::team::Team;

use crate::player_tier::PlayerTier;

/// The share of all clubs, by reputation, that can sign an S-tier staff member, in percent.
const S_TIER_CLUB_SHARE_PERCENT: usize = 10;
/// The share of all clubs, by reputation, that can sign an A-tier staff member, in percent.
const A_TIER_CLUB_SHARE_PERCENT: usize = 40;

/// The error for an S-tier candidate a club's reputation puts out of reach. `pub` because the root
/// crate's hire tests assert the key a refused hire returns.
pub const S_TIER_OUT_OF_REACH_ERROR: &str = "be.error.staffTierOutOfReachS";
/// The error for an A-tier candidate a club's reputation puts out of reach (`pub` as the S one).
pub const A_TIER_OUT_OF_REACH_ERROR: &str = "be.error.staffTierOutOfReachA";

/// The number of clubs with a strictly higher reputation than club `team_id`, or none when the game
/// does not hold it. Clubs of equal reputation share a rank.
fn clubs_above(teams: &[Team], team_id: &str) -> Option<usize> {
    let own = teams.iter().find(|team| team.id == team_id)?;
    Some(
        teams
            .iter()
            .filter(|team| team.reputation > own.reputation)
            .count(),
    )
}

/// Whether a club with `above` clubs ahead of it is among the top `percent` of `club_count` clubs
/// (the share rounded up to whole clubs, so a world of one club is its own top tenth).
fn within_top_share(above: usize, club_count: usize, percent: usize) -> bool {
    above < (club_count * percent).div_ceil(100)
}

/// The best tier club `team_id` can sign: `S`, `A`, or `B` (B and everyone below it). A club the
/// game does not hold can sign B and below.
fn best_tier_a_club_can_sign(teams: &[Team], team_id: &str) -> PlayerTier {
    match clubs_above(teams, team_id) {
        Some(above) if within_top_share(above, teams.len(), S_TIER_CLUB_SHARE_PERCENT) => {
            PlayerTier::S
        }
        Some(above) if within_top_share(above, teams.len(), A_TIER_CLUB_SHARE_PERCENT) => {
            PlayerTier::A
        }
        _ => PlayerTier::B,
    }
}

/// Whether club `team_id` can sign a candidate of `tier`.
fn can_sign(teams: &[Team], team_id: &str, tier: PlayerTier) -> bool {
    match tier {
        PlayerTier::B | PlayerTier::Rest => true,
        PlayerTier::A => matches!(
            best_tier_a_club_can_sign(teams, team_id),
            PlayerTier::S | PlayerTier::A
        ),
        PlayerTier::S => best_tier_a_club_can_sign(teams, team_id) == PlayerTier::S,
    }
}

/// The translation key that says why club `team_id` cannot sign a candidate of `tier`, or none when
/// it can.
pub fn signing_refusal(teams: &[Team], team_id: &str, tier: PlayerTier) -> Option<&'static str> {
    if can_sign(teams, team_id, tier) {
        return None;
    }
    Some(if tier == PlayerTier::S {
        S_TIER_OUT_OF_REACH_ERROR
    } else {
        A_TIER_OUT_OF_REACH_ERROR
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `count` clubs, club `n` with reputation `reputations(n)`.
    fn clubs(count: usize, reputations: impl Fn(usize) -> u32) -> Vec<Team> {
        (0..count)
            .map(|n| {
                let mut team = Team::new(
                    format!("team-{n}"),
                    format!("Club {n}"),
                    "CLB".to_string(),
                    "England".to_string(),
                    "London".to_string(),
                    format!("Ground {n}"),
                    25_000,
                );
                team.reputation = reputations(n);
                team
            })
            .collect()
    }

    /// 440 clubs where club `n` has reputation `1_000 - n`: club 0 is the best, club 439 the worst.
    fn a_ranked_world() -> Vec<Team> {
        clubs(440, |n| 1_000 - n as u32)
    }

    fn best(teams: &[Team], rank: usize) -> PlayerTier {
        best_tier_a_club_can_sign(teams, &format!("team-{rank}"))
    }

    /// Given 440 clubs ranked by reputation
    /// When the best tier each can sign is asked
    /// Then the top 44 (a tenth) can sign S, the next ones up to the 176th (two in five) A, and the
    ///      rest B: the boundaries are exact (rank 43 and 44, rank 175 and 176).
    #[test]
    fn the_top_tenth_signs_s_the_top_two_fifths_a_and_the_rest_b() {
        let world = a_ranked_world();

        assert_eq!(best(&world, 0), PlayerTier::S);
        assert_eq!(best(&world, 43), PlayerTier::S);
        assert_eq!(best(&world, 44), PlayerTier::A);
        assert_eq!(best(&world, 175), PlayerTier::A);
        assert_eq!(best(&world, 176), PlayerTier::B);
        assert_eq!(best(&world, 439), PlayerTier::B);
    }

    /// Given a world of one club (a new career's test world, a package of one)
    /// When it is asked what it can sign
    /// Then it can sign anyone: it is the top tenth of itself.
    #[test]
    fn the_only_club_can_sign_anyone() {
        let world = clubs(1, |_| 300);

        assert_eq!(best(&world, 0), PlayerTier::S);
    }

    /// Given a world of two clubs
    /// When each is asked what it can sign
    /// Then the better one can sign S and the other only B and below (a tenth of two clubs is one
    ///      club, and so is two in five).
    #[test]
    fn in_a_world_of_two_only_the_better_club_signs_the_best() {
        let world = clubs(2, |n| if n == 0 { 800 } else { 200 });

        assert_eq!(best(&world, 0), PlayerTier::S);
        assert_eq!(best(&world, 1), PlayerTier::B);
    }

    /// Given clubs that share a reputation
    /// When they are asked what they can sign
    /// Then they share the rank: a club is behind only the clubs strictly above it, so a tie at the
    ///      top is a tie in what they can sign.
    #[test]
    fn clubs_of_equal_reputation_share_a_rank() {
        let world = clubs(440, |_| 500);

        assert!((0..440).all(|rank| best(&world, rank) == PlayerTier::S));
    }

    /// Given a club the world does not hold
    /// When it is asked what it can sign
    /// Then it is B and below: no standing, no top tier.
    #[test]
    fn an_unknown_club_signs_b_and_below() {
        let world = a_ranked_world();

        assert_eq!(best_tier_a_club_can_sign(&world, "nobody"), PlayerTier::B);
    }

    /// Given a club that can sign A at best
    /// When each of the four tiers is checked
    /// Then S is out of reach and A, B and the rest are within it.
    #[test]
    fn a_club_can_sign_every_tier_up_to_its_best() {
        let world = a_ranked_world();

        assert!(!can_sign(&world, "team-100", PlayerTier::S));
        assert!(can_sign(&world, "team-100", PlayerTier::A));
        assert!(can_sign(&world, "team-100", PlayerTier::B));
        assert!(can_sign(&world, "team-100", PlayerTier::Rest));
        assert!(can_sign(&world, "team-0", PlayerTier::S));
        assert!(!can_sign(&world, "team-439", PlayerTier::A));
        assert!(can_sign(&world, "team-439", PlayerTier::B));
    }

    /// Given a mid club and the bottom club
    /// When each is refused a candidate
    /// Then the mid club is told S is out of reach with the S key, the bottom club A with the A key
    ///      (and S with the S key), and nobody is refused B or below.
    #[test]
    fn the_refusal_names_the_tier_that_is_out_of_reach() {
        let world = a_ranked_world();

        assert_eq!(
            signing_refusal(&world, "team-100", PlayerTier::S),
            Some(S_TIER_OUT_OF_REACH_ERROR)
        );
        assert_eq!(signing_refusal(&world, "team-100", PlayerTier::A), None);
        assert_eq!(
            signing_refusal(&world, "team-439", PlayerTier::A),
            Some(A_TIER_OUT_OF_REACH_ERROR)
        );
        assert_eq!(
            signing_refusal(&world, "team-439", PlayerTier::S),
            Some(S_TIER_OUT_OF_REACH_ERROR)
        );
        assert_eq!(signing_refusal(&world, "team-439", PlayerTier::B), None);
        assert_eq!(signing_refusal(&world, "team-439", PlayerTier::Rest), None);
    }
}
