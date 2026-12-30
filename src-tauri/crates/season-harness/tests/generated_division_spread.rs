//! A division's clubs are as far apart in a nation with two divisions as in a nation with one
//! (#1524).

use season_harness::divisions::spread_by_division_count;
use season_harness::worlds::WorldSpec;

/// Enough worlds for the comparison to be about the rule. A one-division nation's spread swings
/// from about 2 to 3.4 between seeds. This test first read seeds 1 and 2 only and failed with the rule
/// in place, at 0.868: those nations open unusually far apart there (2.68 against 2.53 over all
/// twelve).
/// It reads every seed that was looked at to find that out, and the floor did not move.
const SEEDS: std::ops::RangeInclusive<u64> = 1..=12;

/// The least a two-division nation's spread may be of a one-division nation's. The rule opens these
/// worlds at 0.94 of it; half of a nation's reputations in each division opened them at 0.79.
const LEAST_SHARE_OF_THE_SPREAD: f64 = 0.90;
const MOST_SHARE_OF_THE_SPREAD: f64 = 1.10;

/// Given the shipped world, whose nations have one division or two,
/// When its clubs are rated on the opening day,
/// Then the clubs of one division are as far apart in the nations with two as in those with one.
#[test]
fn a_division_is_as_spread_in_a_two_division_nation_as_in_a_one_division_nation() {
    let worlds = SEEDS.map(|seed| WorldSpec::shipped(seed).build().expect("the world builds"));

    let (one, two) = spread_by_division_count(worlds);
    let one = one.expect("the shipped world has nations with one division");
    let two = two.expect("the shipped world has nations with two divisions");

    eprintln!(
        "SPREAD one-division {one:.3} two-division {two:.3} share {:.3}",
        two / one
    );
    assert!(
        (LEAST_SHARE_OF_THE_SPREAD..=MOST_SHARE_OF_THE_SPREAD).contains(&(two / one)),
        "two-division nations open at a spread of {two:.3}, one-division nations at {one:.3}"
    );
}
