//! A new world sizes every club's ground by its reputation (#678), and nothing else about the
//! world changes: the capacity is still drawn at the same point of the seeded stream, so every
//! club, player and staff member built after it comes out as it always did.

use std::sync::OnceLock;

use domain::team::Team;
use ofm_core::generator::{self, definitions::DefinitionSources};
use ofm_core::stadium_capacity::{CAPACITY_MAX, CAPACITY_MIN, capacity_for};

const SEED: u64 = 20_260_820;

/// The digest of the world the seed generated before the rule, with every capacity set to zero.
/// Recorded from the code at `upstream/develop` (73e0a0a88, three runs agreeing), where the capacity was a uniform
/// draw: the rule may change a capacity and nothing else.
const WORLD_WITHOUT_CAPACITIES_BEFORE_THE_RULE: u64 = 18_320_500_853_712_480_345;

fn world() -> &'static (Vec<Team>, u64) {
    static WORLD: OnceLock<(Vec<Team>, u64)> = OnceLock::new();
    WORLD.get_or_init(|| {
        let (teams, players, staff) =
            generator::generate_world_seeded(SEED, &DefinitionSources::embedded_only());
        let mut without_capacities = teams.clone();
        for team in &mut without_capacities {
            team.stadium_capacity = 0;
        }
        // Through a `Value` first: a club's `player_roles` is a `HashMap`, whose order differs
        // from one run to the next, and a `Value` object is keyed in sorted order.
        let canonical = serde_json::to_value((&without_capacities, &players, &staff))
            .expect("the world serializes");
        let json = canonical.to_string();
        (teams, fnv1a(json.as_bytes()))
    })
}

/// FNV-1a: a hash whose answer does not depend on the toolchain, which `DefaultHasher` does not
/// promise.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Given a world generated from a seed
/// When every capacity is set aside
/// Then the rest of the world is identical to the one the seed generated before the rule: the
///      seeded stream of every other field has not moved
#[test]
fn the_rule_changes_no_field_but_capacity() {
    assert_eq!(
        world().1,
        WORLD_WITHOUT_CAPACITIES_BEFORE_THE_RULE,
        "the world's other fields moved; the digest is printed as the left-hand value"
    );
}

/// Given a generated world
/// When each club's ground is read
/// Then it lies between the smallest and the largest the rule gives its reputation
#[test]
fn every_new_club_has_the_ground_its_reputation_gives() {
    let (teams, _) = world();
    assert!(teams.len() > 100, "a whole world");
    for team in teams {
        let (smallest, largest) = (
            capacity_for(team.reputation, 0.0),
            capacity_for(team.reputation, 1.0),
        );
        assert!(
            (smallest..=largest).contains(&team.stadium_capacity),
            "{} (reputation {}) has {} seats, the rule gives {smallest} to {largest}",
            team.name,
            team.reputation,
            team.stadium_capacity
        );
        assert!((CAPACITY_MIN..=CAPACITY_MAX).contains(&team.stadium_capacity));
    }
}

/// Given a generated world
/// When reputation and capacity are correlated across its clubs
/// Then they are strongly and positively correlated (it was about zero when capacity was a
///      uniform draw)
#[test]
fn a_new_worlds_reputation_and_capacity_move_together() {
    let (teams, _) = world();
    let n = teams.len() as f64;
    let reputation: Vec<f64> = teams.iter().map(|t| f64::from(t.reputation)).collect();
    let capacity: Vec<f64> = teams
        .iter()
        .map(|t| f64::from(t.stadium_capacity))
        .collect();
    let mean = |values: &[f64]| values.iter().sum::<f64>() / n;
    let (mean_r, mean_c) = (mean(&reputation), mean(&capacity));
    let covariance: f64 = reputation
        .iter()
        .zip(&capacity)
        .map(|(r, c)| (r - mean_r) * (c - mean_c))
        .sum();
    let spread = |values: &[f64], mean: f64| values.iter().map(|v| (v - mean).powi(2)).sum::<f64>();
    let correlation = covariance / (spread(&reputation, mean_r) * spread(&capacity, mean_c)).sqrt();
    assert!(correlation > 0.9, "correlation {correlation:.3}");
}

/// Given the same seed generated twice
/// When the grounds are compared
/// Then every club's capacity is the same
#[test]
fn the_same_seed_sizes_every_ground_the_same() {
    let again = generator::generate_world_seeded(SEED, &DefinitionSources::embedded_only()).0;
    let first = &world().0;
    assert_eq!(first.len(), again.len());
    for (a, b) in first.iter().zip(&again) {
        assert_eq!((&a.id, a.stadium_capacity), (&b.id, b.stadium_capacity));
    }
}
