//! A division's clubs are as far apart in a nation with two divisions as in a nation with one
//! (#1524).

use season_harness::divisions::spread_by_division_count;
use season_harness::worlds::WorldSpec;

/// The least a two-division nation's spread may be of a one-division nation's. Half of a nation's
/// reputations in each division opened these worlds at about 0.83 of it.
const LEAST_SHARE_OF_THE_SPREAD: f64 = 0.90;
const MOST_SHARE_OF_THE_SPREAD: f64 = 1.10;

/// Given the shipped world, whose nations have one division or two,
/// When its clubs are rated on the opening day,
/// Then the clubs of one division are as far apart in the nations with two as in those with one.
#[test]
fn a_division_is_as_spread_in_a_two_division_nation_as_in_a_one_division_nation() {
    let worlds: Vec<_> = [1, 2]
        .into_iter()
        .map(|seed| WorldSpec::shipped(seed).build().expect("the world builds"))
        .collect();

    let (one, two) = spread_by_division_count(&worlds);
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
