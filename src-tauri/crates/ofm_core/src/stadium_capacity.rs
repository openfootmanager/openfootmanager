//! How many seats a club's ground has: a function of its reputation.
//!
//! One rule, used twice. A new world sizes each club's ground with it as the club is built
//! (`generator`), and a save made before the rule is resized with it once on load (`db`'s
//! `save_manager`). The two cannot disagree because there is only this function.
//!
//! Capacity was a uniform draw from 10,000 to 80,000, unrelated to reputation, which made the
//! gate a lottery and every income ratio impossible to calibrate (#678). The rule is linear in
//! reputation so that the mean capacity of a world stays close to where the uniform draw left it
//! (45,000; about 46,500 in the shipped world, whose clubs average a reputation of about 520): the
//! change moves gate between clubs and adds about 3% to the league's (estimated from the club mix).
//!
//! A ground an author wrote into a package (a later change) is a value in place of this one: the
//! caller takes it when there is one and asks here when there is not, so nothing here changes.

use crate::stable_hash::stable_hash;
use domain::team::Team;

/// The smallest and largest ground the world has ever held; the rule stays inside them.
pub const CAPACITY_MIN: u32 = 10_000;
pub const CAPACITY_MAX: u32 = 80_000;

/// Reputation runs 0 to 1000; a club at 0 has [`CAPACITY_MIN`] seats and one at 1000 has
/// [`CAPACITY_MAX`] before the spread.
const REPUTATION_SCALE: u32 = 1_000;
const SEATS_ABOVE_THE_MINIMUM_AT_FULL_REPUTATION: u32 = CAPACITY_MAX - CAPACITY_MIN;

/// Two clubs of one reputation differ by up to this share either way.
const SPREAD_PERCENT: f64 = 10.0;

/// Grounds are quoted to the hundred.
const SEAT_ROUNDING: f64 = 100.0;

/// Seats for a club of `reputation`, `position_in_spread` being where it falls in the share by
/// which grounds of one reputation differ: 0.0 is the smallest (10% under the line), 0.5 is on
/// the line, and just under 1.0 is the largest (10% over it). Always within
/// [`CAPACITY_MIN`], [`CAPACITY_MAX`].
pub fn capacity_for(reputation: u32, position_in_spread: f64) -> u32 {
    let reputation = reputation.min(REPUTATION_SCALE);
    let on_the_line = f64::from(
        CAPACITY_MIN + SEATS_ABOVE_THE_MINIMUM_AT_FULL_REPUTATION * reputation / REPUTATION_SCALE,
    );
    let spread = (position_in_spread.clamp(0.0, 1.0) * 2.0 - 1.0) * SPREAD_PERCENT / 100.0;
    let seats = (on_the_line * (1.0 + spread) / SEAT_ROUNDING).round() * SEAT_ROUNDING;
    (seats as u32).clamp(CAPACITY_MIN, CAPACITY_MAX)
}

/// Where a new world's club falls in the spread: the draw the generator has always made for its
/// capacity (`CAPACITY_MIN..CAPACITY_MAX`), read as a position. Keeping that draw is what keeps
/// the seeded stream of everything built after it unchanged.
pub(crate) fn position_of_draw(draw: u32) -> f64 {
    f64::from(draw.saturating_sub(CAPACITY_MIN)) / f64::from(CAPACITY_MAX - CAPACITY_MIN)
}

/// Where a club of an existing save falls in the spread: a pure function of the game's seed and
/// the club's id, so the same save is resized the same way every time it is opened.
fn position_of_club(game_seed: u64, club_id: &str) -> f64 {
    // FNV-1a ends on `(hash ^ last byte) * prime`, so ids that differ only in their last
    // characters (`club-01`, `club-02`) hash to nearly the same top bits and would sit at the
    // same place in the spread. The murmur3 finalizer mixes every bit into every other.
    let mixed = fmix64(stable_hash(club_id.as_bytes(), game_seed));
    // The top 53 bits make a double that is exact and strictly below 1.0.
    (mixed >> 11) as f64 / (1u64 << 53) as f64
}

/// The 64-bit finalizer of MurmurHash3: a bijection that makes each output bit depend on every
/// input bit.
fn fmix64(mut hash: u64) -> u64 {
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    hash ^ (hash >> 33)
}

/// Resize every club of a save made before the rule, the player's club included (one rule for
/// every club). Returns whether any club's ground changed.
///
/// Takes the game's seed and its clubs, not the game: it reads nothing else and writes only the
/// grounds. Runs once, when the save's format is upgraded; only the gate that is paid after it
/// reads the new size, and nothing already posted is touched.
pub fn resize_every_club(seed: u64, teams: &mut [Team]) -> bool {
    let mut changed = false;
    for team in teams {
        let seats = capacity_for(team.reputation, position_of_club(seed, &team.id));
        if team.stadium_capacity != seats {
            team.stadium_capacity = seats;
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::world::start_date_for_year;
    use crate::world::test_fixtures::{manager_for, nation_team};

    const ON_THE_LINE: f64 = 0.5;

    /// Given clubs of reputation 200, 500 and 900 on the line of the rule
    /// When their grounds are sized
    /// Then they are 24,000, 45,000 and 73,000: the rule is linear from 10,000 at 0 to 80,000 at 1000
    #[test]
    fn capacity_rises_linearly_with_reputation() {
        assert_eq!(capacity_for(200, ON_THE_LINE), 24_000);
        assert_eq!(capacity_for(500, ON_THE_LINE), 45_000);
        assert_eq!(capacity_for(900, ON_THE_LINE), 73_000);
    }

    /// Given a higher reputation at every position in the spread
    /// When capacity is asked
    /// Then it never falls as reputation rises, and the 900 club's is above the 200 club's
    #[test]
    fn capacity_never_falls_as_reputation_rises() {
        for position in [0.0, 0.25, 0.5, 0.75, 0.999] {
            let mut previous = 0;
            for reputation in (0..=1_000).step_by(10) {
                let seats = capacity_for(reputation, position);
                assert!(seats >= previous, "rep {reputation} at {position}");
                previous = seats;
            }
            assert!(capacity_for(900, position) > capacity_for(200, position));
        }
    }

    /// Given any reputation, even one past the scale, at the extremes of the spread
    /// When capacity is asked
    /// Then it lies within 10,000 and 80,000
    #[test]
    fn capacity_stays_inside_the_limits_the_world_uses() {
        for reputation in [0, 1, 500, 999, 1_000, 1_500, u32::MAX] {
            for position in [0.0, 0.5, 0.999_999, 1.0, 7.0, -3.0] {
                let seats = capacity_for(reputation, position);
                assert!(
                    (CAPACITY_MIN..=CAPACITY_MAX).contains(&seats),
                    "rep {reputation} at {position} gave {seats}"
                );
            }
        }
        assert_eq!(capacity_for(1_000, 0.999_999), CAPACITY_MAX);
        assert_eq!(capacity_for(0, 0.0), CAPACITY_MIN);
    }

    /// Given a club of reputation 500 (45,000 seats on the line)
    /// When it sits at each end of the spread
    /// Then it has 10% fewer seats (40,500) or 10% more (49,500)
    #[test]
    fn two_clubs_of_one_reputation_differ_by_up_to_ten_percent_either_way() {
        assert_eq!(capacity_for(500, 0.0), 40_500);
        assert_eq!(capacity_for(500, 1.0), 49_500);
    }

    /// Given a ground that falls between two hundreds
    /// When it is sized
    /// Then it is quoted to the nearest hundred (reputation 333 is 33,310 on the line)
    #[test]
    fn grounds_are_quoted_to_the_hundred() {
        assert_eq!(capacity_for(333, ON_THE_LINE), 33_300);
        assert_eq!(capacity_for(337, ON_THE_LINE), 33_600);
    }

    /// Given the draw the generator has always made for a capacity
    /// When it is read as a position in the spread
    /// Then the bottom of the range is 0.0 and the top just under 1.0
    #[test]
    fn the_old_draw_reads_as_a_position_in_the_spread() {
        assert_eq!(position_of_draw(CAPACITY_MIN), 0.0);
        assert!((position_of_draw(45_000) - 0.5).abs() < 1e-9);
        assert!(position_of_draw(CAPACITY_MAX - 1) < 1.0);
    }

    /// Given the same game seed and club id twice, and a different seed and a different id
    /// When each club's position is taken
    /// Then the same inputs agree, the others differ, and every position is inside [0, 1)
    #[test]
    fn a_saves_club_has_the_same_position_every_time() {
        assert_eq!(position_of_club(7, "club-1"), position_of_club(7, "club-1"));
        assert_ne!(position_of_club(7, "club-1"), position_of_club(8, "club-1"));
        assert_ne!(position_of_club(7, "club-1"), position_of_club(7, "club-2"));
        for n in 0..500 {
            let position = position_of_club(11, &format!("club-{n}"));
            assert!((0.0..1.0).contains(&position));
        }
    }

    /// Given nine clubs whose ids differ only in their last character
    /// When each takes its place in the spread under one seed
    /// Then the places span more than half of it: numbered ids do not all get the same ground
    #[test]
    fn clubs_with_numbered_ids_do_not_share_a_place_in_the_spread() {
        let positions: Vec<f64> = (1..=9)
            .map(|n| position_of_club(7, &format!("club-0{n}")))
            .collect();
        let (lowest, highest) = positions
            .iter()
            .fold((1.0_f64, 0.0_f64), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        assert!(highest - lowest > 0.5, "{positions:?}");
    }

    fn game_with_clubs(reputations: &[u32]) -> Game {
        let teams = reputations
            .iter()
            .enumerate()
            .map(|(n, reputation)| nation_team(&format!("club-{n}"), "England", *reputation))
            .collect();
        let clock = GameClock::new(start_date_for_year(2032).unwrap().into());
        let mut game = Game::new(clock, manager_for("club-1"), teams, vec![], vec![], vec![]);
        game.seed = 99;
        game
    }

    /// Given a save whose clubs have grounds unrelated to their reputation
    /// When every club is resized
    /// Then each ground is the rule's for its reputation and the save's seed, the user's club
    ///      included, and a second resize changes nothing
    #[test]
    fn resizing_sets_every_club_by_the_rule_once() {
        let mut game = game_with_clubs(&[150, 500, 950]);

        assert!(resize_every_club(game.seed, &mut game.teams));

        for team in &game.teams {
            let expected = capacity_for(team.reputation, position_of_club(99, &team.id));
            assert_eq!(team.stadium_capacity, expected, "{}", team.id);
        }
        assert_ne!(
            game.teams[1].stadium_capacity, 10_000,
            "the user's club too"
        );
        let sized: Vec<u32> = game.teams.iter().map(|t| t.stadium_capacity).collect();
        assert!(
            !resize_every_club(game.seed, &mut game.teams),
            "a second resize changes nothing"
        );
        assert_eq!(
            sized,
            game.teams
                .iter()
                .map(|t| t.stadium_capacity)
                .collect::<Vec<_>>()
        );
    }
}
